//! T010 slice-2 live proof: the real `TransportExecutor` drives one
//! disk-sourced upload and one disk-persisted download end-to-end against
//! the live B2 API — sha1 equality proven on the bytes that hit disk.
//!
//! Headless (D2): no UI, no bridge — engine + transport + live session.
//!
//! Run (requires live creds):
//! ```text
//! source ../../harness/env_loader.sh   # or export B2_KEY_ID/B2_APP_KEY/B2_BUCKET_ID
//! cargo run -p app-core --example transport_live
//! ```
//! Without creds the example prints a skip line and exits 0 (CI-friendly).
//!
//! Sweep law (same as T008's live script): names under the `t010-live-`
//! prefix are swept BEFORE and AFTER the run; a leftover is a FAILURE.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sha1::{Digest, Sha1};

use app_core::ConnectionError;
use app_core::engine::{BudgetConfig, Budgets, EngineHandle, JobSpec, PayloadSource};
use app_core::transport::{Connections, TransportExecutor};

const PREFIX: &str = "t010-live-";

fn sha1_hex(data: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// Delete any leftover `{PREFIX}*` versions in the bucket. Returns the
/// deleted names — the sweep being non-empty before the run means an
/// earlier run crashed; after the run it must be EMPTY.
async fn sweep(
    session: Arc<b2_client::session::B2Session>,
    bucket_id: &str,
) -> Result<Vec<String>, ConnectionError> {
    let mut deleted = Vec::new();
    let mut start: Option<String> = None;
    loop {
        let params = b2_client::types::files::ListFilesParams {
            start_file_name: start,
            start_file_id: None,
            max_file_count: Some(100),
            prefix: Some(PREFIX.to_string()),
        };
        let page = session
            .list_file_names(bucket_id, &params)
            .await
            .map_err(ConnectionError::from)?;
        for file in &page.files {
            session
                .delete_file_version(&file.file_id, &file.file_name)
                .await
                .map_err(ConnectionError::from)?;
            deleted.push(file.file_name.clone());
        }
        match page.next_file_name {
            Some(next) => start = Some(next),
            None => break,
        }
    }
    Ok(deleted)
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let Ok(key_id) = std::env::var("B2_KEY_ID") else {
        println!("transport_live: SKIP — no B2_KEY_ID in env");
        return;
    };
    let app_key = std::env::var("B2_APP_KEY").expect("B2_APP_KEY alongside B2_KEY_ID");
    let bucket_id = std::env::var("B2_BUCKET_ID").expect("B2_BUCKET_ID alongside B2_KEY_ID");

    tokio::time::timeout(Duration::from_secs(120), run(key_id, app_key, bucket_id))
        .await
        .expect("transport_live: overall timeout 120s");
}

async fn run(key_id: String, app_key: String, bucket_id: String) {
    let session = Arc::new(
        b2_client::session::B2Session::authorize(&key_id, &app_key)
            .await
            .expect("authorize"),
    );

    // ---- sweep before ----
    let stale = sweep(Arc::clone(&session), &bucket_id)
        .await
        .expect("pre-sweep");
    if !stale.is_empty() {
        println!("pre-sweep deleted {} stale file(s)", stale.len());
    }

    // ---- wire the engine to the real transport ----
    let connections = Arc::new(Connections::new());
    connections.register(1, Arc::clone(&session));
    let executor = TransportExecutor::new(Arc::clone(&connections));
    let engine = EngineHandle::start(
        executor,
        Budgets::new(BudgetConfig {
            global: 2,
            per_connection: 2,
        }),
        app_core::engine::RetryPolicy::default(),
        256,
    );

    // ---- deterministic source file on disk ----
    let size = 262_144usize; // 256 KiB comfortably small-file
    let content: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    let expected_sha1 = sha1_hex(&content);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_secs();
    let file_name = format!("{PREFIX}{stamp}.bin");
    let source_path: PathBuf = std::env::temp_dir().join(format!("{file_name}.src"));
    let destination: PathBuf = std::env::temp_dir().join(format!("{file_name}.dst"));
    std::fs::write(&source_path, &content).expect("source written");

    // ---- job 1: upload FROM DISK ----
    let upload = JobSpec::Upload {
        connection_id: 1,
        bucket_id: bucket_id.clone(),
        file_name: file_name.clone(),
        content_type: "application/octet-stream".into(),
        source: PayloadSource::File(source_path.clone()),
        expected_sha1: None, // engine prepares its own digest of the sent bytes
    };
    let upload_id = engine.enqueue(upload);
    let snap = engine.settled(upload_id).await;
    println!(
        "upload: {:?} attempts={} bytes {}/{}",
        snap.state, snap.attempts, snap.bytes_done, snap.bytes_total
    );
    assert!(
        matches!(snap.state, app_core::engine::JobState::Done),
        "upload job must settle Done, got {:?} ({:?})",
        snap.state,
        snap.outcome
    );
    assert_eq!(snap.bytes_done, size as u64, "upload reports exact bytes");
    let outcome_text = match snap.outcome.as_ref() {
        Some(o) => format!("{o:?}"),
        None => String::new(),
    };
    assert!(outcome_text.contains("Completed"));

    // file_id via listing (the GUI-shaped path: list → act on the name).
    let listing = session
        .list_file_names(
            &bucket_id,
            &b2_client::types::files::ListFilesParams {
                start_file_name: None,
                start_file_id: None,
                max_file_count: Some(10),
                prefix: Some(file_name.clone()),
            },
        )
        .await
        .expect("listing after upload");
    let listing_entry = listing
        .files
        .iter()
        .find(|f| f.file_name == file_name)
        .expect("uploaded file visible in bucket");
    let file_id = listing_entry.file_id.clone();
    assert_eq!(
        listing_entry.content_sha1, expected_sha1,
        "server sha1 matches locally-computed source digest"
    );

    // ---- job 2: download TO DISK ----
    let download = JobSpec::Download {
        connection_id: 1,
        bucket_id: bucket_id.clone(),
        file_id: file_id.clone(),
        file_name: file_name.clone(),
        expected_sha1: expected_sha1.clone(),
        destination: Some(destination.clone()),
    };
    let download_id = engine.enqueue(download);
    let snap = engine.settled(download_id).await;
    println!(
        "download: {:?} attempts={} bytes {}/{}",
        snap.state, snap.attempts, snap.bytes_done, snap.bytes_total
    );
    assert!(
        matches!(snap.state, app_core::engine::JobState::Done),
        "download job must settle Done, got {:?} ({:?})",
        snap.state,
        snap.outcome
    );

    // ---- round-trip proof on the bytes that hit DISK ----
    let landed = std::fs::read(&destination).expect("destination readable");
    assert_eq!(landed.len(), size, "byte length round-trips");
    assert_eq!(
        sha1_hex(&landed),
        expected_sha1,
        "sha1(disk-landed bytes) == sha1(disk-source bytes)"
    );
    println!("round trip: sha1 {expected_sha1} — disk→B2→disk exact");

    // ---- cleanup: delete the uploaded version + sweep + local files ----
    session
        .delete_file_version(&file_id, &file_name)
        .await
        .expect("delete uploaded version");
    let leftovers = sweep(Arc::clone(&session), &bucket_id)
        .await
        .expect("post-sweep");
    assert!(
        leftovers.is_empty(),
        "sweep law: nothing left under the prefix"
    );
    let _ = std::fs::remove_file(&source_path);
    let _ = std::fs::remove_file(&destination);

    println!("transport_live: OK — disk upload + disk download + round-trip sha1, live, headless");
}
