//! T017 done-condition 1, LIVE (2026-12-08): per-key version history round
//! trip against the real bucket — upload two versions, live-walk, restore
//! head-copy + re-list truth, hide + unhide marker truth, freeze-and-run a
//! permanent delete, then prove the name is GONE from listing truth.
//! Client-level on purpose (the engine verbs ride tested copy laws).
//!
//! Env: B2_KEY_ID, B2_APP_KEY, B2_BUCKET_ID (crates/harness/env_loader.sh).
//! Scratch prefix: t017-live/ — swept before and after, never /tmp.

use std::sync::Arc;
use std::time::Duration;

use app_core::versions::{
    PAGE_SIZE, VersionEntry, VersionListing, VersionsPage, list_versions_for_key,
    perm_delete_targets, restore_target, unhide_target,
};

const PREFIX: &str = "t017-live/";
const KEY: &str = "t017-live/zz-roundtrip.txt";

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let Ok(key_id) = std::env::var("B2_KEY_ID") else {
        println!("versions_live: SKIP — no B2_KEY_ID in env");
        return;
    };
    let app_key = std::env::var("B2_APP_KEY").expect("B2_APP_KEY alongside B2_KEY_ID");
    let bucket_id = std::env::var("B2_BUCKET_ID").expect("B2_BUCKET_ID alongside B2_KEY_ID");

    tokio::time::timeout(Duration::from_secs(240), run(&key_id, &app_key, &bucket_id))
        .await
        .expect("versions_live: overall timeout 240s");
}

async fn run(key_id: &str, app_key: &str, bucket_id: &str) {
    let session = Arc::new(
        b2_client::session::B2Session::authorize(key_id, app_key)
            .await
            .expect("authorize"),
    );

    // ---- pre-sweep the scratch prefix ----
    sweep(&session, bucket_id).await;
    println!("pre-sweep ok");

    // ---- two versions of one key ----
    let v1_payload = vec![0x41u8; 32 * 1024];
    let v2_payload = vec![0x42u8; 64 * 1024];
    let upload = session.get_upload_url(bucket_id).await.expect("upload url");
    let v1 = session
        .upload_file(&upload, KEY, "text/plain", v1_payload)
        .await
        .expect("version 1 upload");
    let upload = session.get_upload_url(bucket_id).await.expect("upload url");
    let v2 = session
        .upload_file(&upload, KEY, "text/plain", v2_payload)
        .await
        .expect("version 2 upload");
    assert!(v2.upload_timestamp >= v1.upload_timestamp, "v2 is newer");

    // ---- LIVE walk 1: two rows, head is v2, nothing truncated ----
    let listing = walk(&session, bucket_id).await;
    assert_eq!(listing.key, KEY);
    assert!(!listing.truncated, "walk must not report truncation");
    assert_eq!(listing.rows.len(), 2, "two versions walked");
    assert_eq!(listing.rows[0].file_id, v2.file_id, "newest first");
    assert!(
        listing.rows.iter().all(|r| !r.delete_marker),
        "no markers yet"
    );
    println!("WALK 1 ok — 2 versions, head=v2");

    // ---- RESTORE v1: pure copy-into-place, re-list truth ----
    let target = restore_target(&listing, &v1.file_id).expect("v1 is restorable");
    assert_eq!(target.key, KEY);
    let restored = session
        .copy_file(&v1.file_id, KEY)
        .await
        .expect("server-side restore copy");
    let after_restore = walk(&session, bucket_id).await;
    assert_eq!(after_restore.rows.len(), 3, "restore STACKS the head");
    assert_eq!(
        after_restore.rows[0].file_id, restored.file_id,
        "the copy is the newest head"
    );
    assert!(
        after_restore.rows.iter().any(|r| r.file_id == v2.file_id),
        "the previous head stays (accumulation law)"
    );
    assert!(
        after_restore.rows.iter().any(|r| r.file_id == v1.file_id),
        "the restored-from version stays"
    );
    println!("RESTORE ok — head re-listed as the copy, stack keeps both");

    // ---- HIDE: marker is DATA in the history ----
    let _hidden = session.hide_file(bucket_id, KEY).await.expect("hide");
    let after_hide = walk(&session, bucket_id).await;
    assert_eq!(after_hide.rows.len(), 4, "marker walks as a row");
    assert!(
        after_hide.rows[0].delete_marker,
        "the newest row is the marker (hidden view)"
    );

    // ---- UNHIDE: delete exactly the marker the walk flagged ----
    let marker = unhide_target(&after_hide).expect("name is hidden");
    let marker_id = marker.file_id.to_owned();
    session
        .delete_file_version(&marker_id, KEY)
        .await
        .expect("delete the marker version");
    let after_unhide = walk(&session, bucket_id).await;
    assert_eq!(after_unhide.rows.len(), 3, "marker gone from truth");
    assert!(
        after_unhide.rows.iter().all(|r| !r.delete_marker),
        "no markers left"
    );
    println!("HIDE+UNHIDE ok — marker rides the history and dies on unhide");

    // ---- PERMANENT DELETE: freeze the plan, run it, prove the name gone ----
    let plan = perm_delete_targets(&after_unhide).expect("complete walk backs the plan");
    assert_eq!(plan.len(), 3, "plan = every row the walk saw");
    for row in plan {
        session
            .delete_file_version(&row.file_id, KEY)
            .await
            .expect("perm-delete one version");
    }
    let after_delete = walk(&session, bucket_id).await;
    assert!(
        after_delete.rows.is_empty(),
        "the name is GONE from listing truth"
    );
    println!("PERM-DELETE ok — walk-back after the plan lists zero rows");

    // ---- post-sweep safety ----
    sweep(&session, bucket_id).await;
    println!("versions_live: ROUND-TRIP COMPLETE");
}

/// The LIVE walk seam: `b2_list_file_versions` at the key, mapped into the
/// app-core page shape, walked by the production `list_versions_for_key`.
async fn walk(session: &b2_client::session::B2Session, bucket_id: &str) -> VersionListing {
    list_versions_for_key(KEY, |start_name, start_id| {
        let params = b2_client::types::files::ListFilesParams {
            start_file_name: start_name,
            start_file_id: start_id,
            max_file_count: Some(PAGE_SIZE),
            prefix: Some(PREFIX.to_string()),
        };
        let page = block_on(session.list_file_versions(bucket_id, &params))
            .map_err(|e| b2_to_browse(&e))?;

        Ok(VersionsPage {
            entries: page
                .files
                .iter()
                .map(|f| VersionEntry {
                    file_id: f.file_id.clone(),
                    key: f.file_name.clone(),
                    content_length: f.content_length,
                    content_sha1: f.content_sha1.clone(),
                    content_type: f.content_type.clone(),
                    upload_timestamp: f.upload_timestamp,
                    action: f.action.clone(),
                })
                .collect(),
            next_file_name: page.next_file_name,
            next_file_id: page.next_file_id,
        })
    })
    .expect("walk never fails live")
}

/// The fetch closure is sync (the seam's law) — bridge it over the tokio
/// runtime handle.
fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(fut))
}

fn b2_to_browse(e: &b2_client::error::B2Error) -> app_core::browse::BrowseError {
    match e {
        b2_client::error::B2Error::B2 {
            status,
            code,
            message,
            ..
        } => app_core::browse::BrowseError::Listing {
            status: Some(*status),
            code: code.clone(),
            message: message.clone(),
        },
        other => app_core::browse::BrowseError::Listing {
            status: None,
            code: "transport".into(),
            message: other.to_string(),
        },
    }
}

async fn sweep(session: &b2_client::session::B2Session, bucket_id: &str) {
    let mut start: Option<String> = None;
    loop {
        let params = b2_client::types::files::ListFilesParams {
            start_file_name: start,
            start_file_id: None,
            max_file_count: Some(100),
            prefix: Some(PREFIX.to_string()),
        };
        let page = session
            .list_file_versions(bucket_id, &params)
            .await
            .expect("sweep page");
        for f in &page.files {
            session
                .delete_file_version(&f.file_id, &f.file_name)
                .await
                .expect("sweep delete");
        }
        match page.next_file_name {
            Some(next) => start = Some(next),
            None => break,
        }
    }
}
