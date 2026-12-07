//! Small live directory-upload probe (T015 tail close-out, 2026-12-08).
//!
//! The Tier-B copy leg caught the prefix-drop bug on a 5.5 GB batch; that
//! law is unit-pinned offline. This probe re-proves the FIXED engine on the
//! wire with a MINUTES-scale tree (multipart/kill/repair laws were already
//! live-proven by the copy leg phases):
//!
//!   - a tiny tree (root file + nested file + EMPTY marker) enqueued under
//!     a probe prefix lands as `prefix/rel` keys — never bare at the root;
//!   - the zero-byte child uploads clean (Content-Length: 0 — the 411 law);
//!   - per-key sha1 + length from the server listing equal the local disk.
//!
//! Creds: B2_KEY_ID / B2_APP_KEY / B2_BUCKET_ID in env (env_loader.sh).
//! Tree lives under var/run/ (repo-local, /tmp banned for state).

use app_core::engine::{BudgetConfig, RetryPolicy};
use app_core::engine_surface::TransferEngine;
use b2_client::types::files::ListFilesParams;
use sha1::{Digest, Sha1};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PREFIX: &str = "t015-dirprobe/";

fn main() {
    for var in ["B2_KEY_ID", "B2_APP_KEY", "B2_BUCKET_ID"] {
        assert!(std::env::var(var).is_ok(), "missing env {var}");
    }
    let key_id = std::env::var("B2_KEY_ID").unwrap();
    let app_key = std::env::var("B2_APP_KEY").unwrap();
    let bucket_id = std::env::var("B2_BUCKET_ID").unwrap();

    // ---- tree (repo-local scratch) ----
    let tree: PathBuf = ["var", "run", "20261208", "dir-probe", "tree"]
        .iter()
        .collect();
    std::fs::create_dir_all(tree.join("sub")).expect("tree dirs");
    let top = tree.join("top.bin");
    let nested = tree.join("sub/nested.bin");
    let marker = tree.join("empty-marker.bin");
    std::fs::write(&top, vec![0xAB; 64 * 1024]).expect("top.bin");
    std::fs::write(&nested, vec![0xCD; 128 * 1024]).expect("nested.bin");
    std::fs::write(&marker, Vec::<u8>::new()).expect("empty-marker.bin");
    let sha_of = |p: &PathBuf| {
        let mut h = Sha1::new();
        h.update(std::fs::read(p).expect("read"));
        h.finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let local: Vec<(String, String, u64)> = [&top, &nested, &marker]
        .iter()
        .map(|p| {
            (
                format!("{PREFIX}{}", p.strip_prefix(&tree).expect("rel").display()),
                sha_of(p),
                std::fs::metadata(p).expect("meta").len(),
            )
        })
        .collect();

    // ---- wire session + engine (sync facade; async only at the edges) ----
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let session = Arc::new(
        rt.block_on(b2_client::session::B2Session::authorize(&key_id, &app_key))
            .expect("authorize"),
    );
    let engine = TransferEngine::spawn(
        RetryPolicy::default(),
        BudgetConfig {
            global: 2,
            per_connection: 2,
        },
        64,
    );
    let conn = engine.attach_session(Arc::clone(&session));

    // ---- enqueue the FIXED directory upload ----
    let batch = engine
        .enqueue_upload_directory(conn, bucket_id.clone(), &tree, PREFIX)
        .expect("directory batch enqueued");
    println!("DIR-PROBE-ENQUEUED batch={batch} prefix={PREFIX}");

    // ---- settle (minutes at worst on 192 KiB + 0 bytes) ----
    let start = Instant::now();
    loop {
        let snaps = engine.batch_child_snapshots(batch).expect("children");
        assert_eq!(snaps.len(), 3, "three children enqueued");
        if snaps.iter().all(|s| {
            matches!(
                s.state,
                app_core::engine::JobState::Done | app_core::engine::JobState::Failed
            )
        }) {
            let failed: Vec<_> = snaps
                .iter()
                .filter(|s| s.state == app_core::engine::JobState::Failed)
                .collect();
            assert!(failed.is_empty(), "children failed: {failed:?}");
            for s in &snaps {
                println!("child done: {} ({} bytes)", s.name, s.bytes_total);
            }
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(300),
            "children never settled"
        );
        std::thread::sleep(Duration::from_millis(200));
    }

    // ---- wire truth: keys = prefix/rel; listing sha1+len match disk ----
    let listing = rt
        .block_on(session.list_file_names(
            &bucket_id,
            &ListFilesParams {
                start_file_name: None,
                start_file_id: None,
                max_file_count: Some(100),
                prefix: Some(PREFIX.to_string()),
            },
        ))
        .expect("probe listing");
    let wire: std::collections::HashMap<String, (String, u64)> = listing
        .files
        .iter()
        .map(|f| {
            (
                f.file_name.clone(),
                (f.content_sha1.clone(), f.content_length),
            )
        })
        .collect();
    assert_eq!(
        wire.len(),
        3,
        "exactly the probe keys under the prefix: {wire:?}"
    );
    for (key, want_sha, want_len) in &local {
        let got = wire
            .get(key)
            .unwrap_or_else(|| panic!("missing remote key {key}"));
        assert_eq!(got.0, *want_sha, "sha1 lane for {key}");
        assert_eq!(got.1, *want_len, "length lane for {key}");
        println!("verified on the wire: {key} ({} bytes)", got.1);
    }
    println!("DIR-PROBE-PASS — prefix law live-proven; zero-byte child stored clean");
}
