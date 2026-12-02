//! T007 slice-4 LIVE smoke — large-file family against real B2.
//!
//! Run: `source crates/harness/env_loader.sh && cargo run -p b2-client --example slice4_smoke`
//!
//! Flow:
//! 1. cleanup: cancel any leftover unfinished `t007 slice4` files, delete
//!    leftover names (self-cleaning like the slice-3 smoke)
//! 2. finished flow: start → TWO parts (5MB + 1KB) through ONE reusable
//!    part URL → list_parts → finish → download assembled → verify sha1
//!    (the assembled receipt says `contentSha1: "none"` — the bytes are the
//!    verification path) → delete the version
//! 3. cancel flow: start a second large file → see it in
//!    list_unfinished_large_files → cancel → listing empty
//!
//! Prints only what is verifiable without credentials: counts, booleans,
//! sizes, part numbers. No tokens, no urls, no ids, no account/bucket names.

use std::collections::BTreeMap;

use b2_client::B2Error;
use b2_client::B2Session;
use b2_client::types::large_file::{ListPartsParams, ListUnfinishedFilesParams};
use sha1::{Digest, Sha1};

fn make_part(len: usize, salt: u8) -> Vec<u8> {
    (0..len)
        .map(|i| ((i + salt as usize) % 251) as u8)
        .collect()
}

fn sha1(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

#[tokio::main]
async fn main() -> Result<(), B2Error> {
    let key_id = std::env::var("B2_KEY_ID").map_err(|_| B2Error::B2 {
        status: 0,
        code: "missing_env".into(),
        message: "B2_KEY_ID not set".into(),
        retry_after: None,
    })?;
    let app_key = std::env::var("B2_APP_KEY").map_err(|_| B2Error::B2 {
        status: 0,
        code: "missing_env".into(),
        message: "B2_APP_KEY not set".into(),
        retry_after: None,
    })?;
    let bucket_id = std::env::var("B2_BUCKET_ID").map_err(|_| B2Error::B2 {
        status: 0,
        code: "missing_env".into(),
        message: "B2_BUCKET_ID not set".into(),
        retry_after: None,
    })?;

    let session = B2Session::authorize(&key_id, &app_key).await?;
    println!("authorized");

    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock before epoch")
        .as_millis() as u64;
    let name_a = format!("t007 slice4 smoke {ms} é.bin");

    // ---- 1. cleanup leftovers from previous runs ----
    let unfinished = session
        .list_unfinished_large_files(
            &bucket_id,
            &ListUnfinishedFilesParams {
                name_prefix: Some("t007 slice4".into()),
                ..Default::default()
            },
        )
        .await?;
    for f in &unfinished.files {
        session.cancel_large_file(&f.file_id).await?;
        println!("cancelled leftover unfinished: {:?}", f.file_name);
    }
    println!(
        "leftover unfinished files cancelled: {}",
        unfinished.files.len()
    );

    // ---- 2. finished flow: two parts, one reusable part URL ----
    let meta = BTreeMap::from([("purpose".to_string(), "t007 slice4 smoke".to_string())]);
    let p1 = make_part(5_000_000, 7); // == recommendedPartSize lower bound probe
    let p2 = make_part(1024, 11); // last part may be small (live fact)
    let s1 = sha1(&p1);
    let s2 = sha1(&p2);

    let started = session
        .start_large_file(&bucket_id, &name_a, "application/octet-stream", Some(&meta))
        .await?;
    println!(
        "started: name-round-trip={} contentLength=0 start-shape-full={}",
        started.file_name == name_a,
        started.file_retention.is_some() // start receipt = full FileInfo family
    );

    let part_url = session.get_upload_part_url(&started.file_id).await?;
    let r1 = session
        .upload_part(&part_url.upload_url, &part_url.authorization_token, 1, &p1)
        .await?;
    let r2 = session
        .upload_part(&part_url.upload_url, &part_url.authorization_token, 2, &p2)
        .await?; // SAME URL reused — live-proven law
    println!(
        "parts: r1.partNumber={} r1.sha1ok={} | r2.partNumber={} r2.sha1ok={} (URL reused)",
        r1.part_number,
        r1.content_sha1 == s1,
        r2.part_number,
        r2.content_sha1 == s2
    );

    let listed = session
        .list_parts(&started.file_id, &ListPartsParams::default())
        .await?;
    println!(
        "list_parts: count={} nextPartNumber-empty={} sizes=({},{})",
        listed.parts.len(),
        listed.next_part_number.is_none(),
        listed
            .parts
            .iter()
            .find(|p| p.part_number == 1)
            .map(|p| p.content_length)
            .unwrap_or(0),
        listed
            .parts
            .iter()
            .find(|p| p.part_number == 2)
            .map(|p| p.content_length)
            .unwrap_or(0)
    );

    let finished = session
        .finish_large_file(&started.file_id, &[s1.clone(), s2.clone()])
        .await?;
    println!(
        "finished: contentSha1=\"{}\" (assembled = none, bytes verify) md5-absent={}",
        finished.content_sha1,
        finished.content_md5.is_none()
    );

    let assembled: Vec<u8> = p1.iter().copied().chain(p2.iter().copied()).collect();
    let downloaded = session.download_file_by_id(&finished.file_id).await?;
    println!(
        "download assembled: sha1-matches={} bytes={} name-round-trip={}",
        sha1(&downloaded.bytes) == sha1(&assembled),
        downloaded.bytes.len(),
        downloaded.file_name == name_a
    );
    assert_eq!(
        5_000_000_usize
            .checked_add(1024) // sizes on this 64-bit path; usize law noted
            .expect("5MB+1KB always fits usize"),
        downloaded.bytes.len(),
        "assembled download must equal p1+p2 bytes"
    );

    let del = session
        .delete_file_version(&finished.file_id, &name_a)
        .await?;
    println!("deleted assembled version: {:?}", del.file_name == name_a);

    // ---- 3. cancel flow ----
    let name_b = format!("t007 slice4 smoke cancel {ms}.bin");
    let started_b = session
        .start_large_file(&bucket_id, &name_b, "application/octet-stream", None)
        .await?;
    let listed_b = session
        .list_unfinished_large_files(
            &bucket_id,
            &ListUnfinishedFilesParams {
                name_prefix: Some("t007 slice4".into()),
                ..Default::default()
            },
        )
        .await?;
    println!(
        "unfinished listing (before cancel): {} file(s)",
        listed_b.files.len()
    );
    let cancelled = session.cancel_large_file(&started_b.file_id).await?;
    println!(
        "cancelled: name-round-trip={} (receipt = 4 fields)",
        cancelled.file_name == name_b
    );
    let listed_c = session
        .list_unfinished_large_files(
            &bucket_id,
            &ListUnfinishedFilesParams {
                name_prefix: Some("t007 slice4".into()),
                ..Default::default()
            },
        )
        .await?;
    println!(
        "unfinished listing (after cancel): {} file(s)",
        listed_c.files.len()
    );

    println!("SLICE-4 SMOKE COMPLETE");
    Ok(())
}
