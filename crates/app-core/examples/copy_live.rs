//! T016 S2 + T015 merged live leg (Leg W): one synthetic ~5.2 GiB budget
//! drives BOTH live proofs against the real B2 wire.
//!
//! PASS A (T015 + T016 slice 3): a directory batch (5.2 GiB pattern file +
//! small pattern files + one 0-byte file) is uploaded via the REAL facade
//! path (`enqueue_upload_directory` → per-child jobs → persisted batch
//! registry); the runner SIGKILLs the process MID-FLIGHT (children claimed
//! and running — the slice-3 repair law's honest scenario); a fresh process
//! recovers, `boot_batch_registry` repairs the grouping (settled children
//! stay, the rest re-enqueue), `resume_batch` finishes everything, and the
//! small files are download-hash verified live.
//!
//! PASS B (T016 slice 2): the uploaded >5 GB source is server-side copied
//! through the real `enqueue_copy_file` routing (`CopyLarge`: started
//! destination large file + one `b2_copy_part` per slice + finish, no bytes
//! cross the engine); the runner SIGKILLs once ≥2 durable slice receipts
//! exist; recovery resumes at the FIRST NON-ABSORBED SLICE, finishes, and
//! the destination is length-verified (server-side copy parts are
//! byte-identical by B2 construction; a 5.2 GiB full-buffer download is
//! deliberately not repeated — the small files carry the byte-exact proof).
//!
//! Laws shared with `kill_live` (T011):
//!   * throwaway app.db via `XDG_DATA_HOME` (runner sets it per pass);
//!   * prefix sweep law — `t016-copy-live/` versions swept before and after;
//!   * secrets stay in the git-ignored `env_loader.sh`;
//!   * the kill is a real SIGKILL to a tracked PID — never graceful;
//!   * durable receipts are db-polled, never trusted from RAM.
//!
//! Modes: phase0-dir | phase1-dir | phase0-copy | phase1-copy | sweep |
//! inspect. Wire modes skip cleanly without creds (CI-safe).
//!
//! Threading law: app-core's facade calls the process-global `runtime()`
//! internally; this example therefore runs its own explicit runtime only in
//! `main` thread coordinates — every facade call happens on the plain main
//! thread, every async session op is `rt.block_on` from it (never from
//! inside an async context).

use sha1::{Digest, Sha1};

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_core::engine::{
    BudgetConfig, CheckpointPayload, DbCheckpoints, DbHistory, JobState, RetryPolicy,
};
use app_core::engine_surface::TransferEngine;

const PREFIX: &str = "t016-copy-live/";
const MIB: u64 = 1024 * 1024;
const BIG_BYTES: u64 = 5 * 1024 * 1024 * 1024 + 200 * 1024 * 1024; // 5.2 GiB
const SMALL_BYTES: &[u64] = &[131_072, MIB, 7 * MIB];
/// big + 3 smalls + the 0-byte marker = the whole tree.
const DIR_TREE_FILES: usize = SMALL_BYTES.len() + 2;

/// Deterministic content law: every 1 MiB chunk is `(i % 251)` — so any
/// byte-prefix of the file is a prefix of one chunk and `pattern_bytes(n)`
/// verifies small-file digests cheaply.
fn write_pattern_file(path: &std::path::Path, size: u64) -> String {
    use std::io::Write;
    let chunk: Vec<u8> = (0..(MIB as usize)).map(|i| (i % 251) as u8).collect();
    let mut hasher = Sha1::new();
    let mut file = std::fs::File::create(path).expect("source file created");
    let mut left = size;
    while left > 0 {
        let take = left.min(MIB) as usize;
        hasher.update(&chunk[..take]);
        file.write_all(&chunk[..take]).expect("source write");
        left -= take as u64;
    }
    file.sync_all().expect("source flushed");
    hex::encode(hasher.finalize())
}

fn pattern_sha1(size: u64) -> String {
    let mut hasher = Sha1::new();
    let chunk: Vec<u8> = (0..(MIB as usize)).map(|i| (i % 251) as u8).collect();
    let mut left = size;
    while left > 0 {
        let take = left.min(MIB) as usize;
        hasher.update(&chunk[..take]);
        left -= take as u64;
    }
    hex::encode(hasher.finalize())
}

/// Build (or reuse) the synthetic tree under `root`; returns its (name,
/// size) pairs. Deterministic sizes make reuse cheap across phases.
fn build_tree(root: &std::path::Path) -> Vec<(String, u64)> {
    std::fs::create_dir_all(root).expect("tree root");
    let mut out = Vec::new();
    let big = "big-source.bin".to_string();
    let big_path = root.join(&big);
    let big_on_disk =
        big_path.exists() && std::fs::metadata(&big_path).map(|m| m.len()).ok() == Some(BIG_BYTES);
    if !big_on_disk {
        if big_path.exists() {
            std::fs::remove_file(&big_path).expect("stale big file removed");
        }
        write_pattern_file(&big_path, BIG_BYTES);
    }
    out.push((big, BIG_BYTES));
    for (idx, size) in SMALL_BYTES.iter().enumerate() {
        let name = format!("small-{idx}.bin");
        let path = root.join(&name);
        let on_disk =
            path.exists() && std::fs::metadata(&path).map(|m| m.len()).ok() == Some(*size);
        if !on_disk {
            if path.exists() {
                std::fs::remove_file(&path).expect("stale small file removed");
            }
            write_pattern_file(&path, *size);
        }
        out.push((name, *size));
    }
    let empty = "empty-marker.bin".to_string();
    let path = root.join(&empty);
    if !path.exists() {
        std::fs::File::create(&path).expect("empty file created");
    }
    out.push((empty, 0));
    out
}

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Delete (and report) every finished or unfinished `t016-copy-live…`
/// version in the bucket — the EXIT-trap cleaner and pre-run sweep.
fn sweep_wire(
    rt: &tokio::runtime::Runtime,
    session: &Arc<b2_client::session::B2Session>,
    bucket_id: &str,
) -> String {
    let mut report = String::new();
    for file in rt
        .block_on(session.list_unfinished_files_all(bucket_id))
        .expect("unfinished list")
    {
        if file.file_name.starts_with("t016-copy-live") {
            rt.block_on(session.cancel_large_file(&file.file_id))
                .expect("unfinished cancel");
            report.push_str(&format!("cancelled:{} ", file.file_name));
        }
    }
    rt.block_on(async {
        let mut start: Option<String> = None;
        loop {
            let page = session
                .list_file_names(
                    bucket_id,
                    &b2_client::types::files::ListFilesParams {
                        start_file_name: start,
                        start_file_id: None,
                        max_file_count: Some(100),
                        prefix: Some("t016-copy-live".to_string()),
                    },
                )
                .await
                .expect("finished list");
            if page.files.is_empty() {
                break;
            }
            for file in &page.files {
                session
                    .delete_file_version(&file.file_id, &file.file_name)
                    .await
                    .expect("delete version");
                report.push_str(&format!("deleted:{} ", file.file_name));
            }
            start = page.next_file_name.clone();
            if page.next_file_name.is_none() {
                break;
            }
        }
    });
    report
}

fn ledger_json() -> String {
    let rows = app_core::db::shared_db()
        .with(|db| db.load_unfinished_jobs())
        .expect("ledger readable");
    let lines: Vec<String> = rows
        .iter()
        .map(|(record, payload)| {
            let payload = payload.as_deref().unwrap_or("null");
            format!(
                "{{\"job_id\":{},\"remote_key\":\"{}\",\"parts_sent\":{},\"payload\":{}}}",
                record.job_id, record.remote_key, record.parts_sent, payload
            )
        })
        .collect();
    format!("[{}]", lines.join(","))
}

/// Durable slice/part receipts for one job (db poll, never RAM-only).
fn wait_durable_completed(job_id: u64, want: usize) -> CheckpointPayload {
    let start = std::time::Instant::now();
    loop {
        match app_core::db::shared_db().with(|db| db.read_checkpoint(job_id)) {
            Ok(None) => {
                assert!(
                    start.elapsed() < Duration::from_secs(7200),
                    "checkpoint row never appeared for {job_id}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(Some(payload)) => {
                let parsed = CheckpointPayload::from_json(&payload).expect("payload parses");
                let large = parsed.large.as_ref().expect("multipart/copy payload");
                if large.completed.len() >= want {
                    return parsed;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(7200),
                    "durable receipts never reached {want} for {job_id}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("checkpoint poll failed: {e}"),
        }
    }
}

fn engine(recover: bool) -> Arc<TransferEngine> {
    TransferEngine::spawn_with_sinks(
        RetryPolicy::default(),
        BudgetConfig {
            global: 2,
            per_connection: 2,
        },
        1024,
        Arc::new(DbHistory),
        Arc::new(DbCheckpoints),
        recover,
    )
}

fn wait_settled(engine: &TransferEngine, job_id: u64) -> app_core::engine::JobSnapshot {
    let start = std::time::Instant::now();
    // 6h: at the wire-throttle rate (~min per 100 MB slice), finishing the
    // tail of the 56-slice big copy legitimately outlives the old 2h assert,
    // which killed the engine mid-upload and orphaned the leg.
    loop {
        let snap = engine.snapshot(job_id).expect("child visible");
        if matches!(snap.state, JobState::Done | JobState::Failed) {
            return snap;
        }
        assert!(
            start.elapsed() < Duration::from_secs(6 * 3600),
            "child {job_id} never settled: {:?}",
            snap.state
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

struct Flags {
    src: Option<PathBuf>,
    dest: Option<String>,
}

fn parse_flags() -> Flags {
    let mut it = std::env::args().skip(2);
    let mut flags = Flags {
        src: None,
        dest: None,
    };
    while let Some(arg) = it.next() {
        let mut next = || {
            it.next()
                .unwrap_or_else(|| panic!("flag {arg} needs a value"))
        };
        match arg.as_str() {
            "--src" => flags.src = Some(PathBuf::from(next())),
            "--dest" => flags.dest = Some(next()),
            other => panic!("unknown flag {other}"),
        }
    }
    flags
}

/// The db-backed browse walk (seeds the object cache + freshness stamp —
/// the same data path `enqueue_copy_file` enforces), paged through the real
/// session. Runs on the main thread; pages block on the example runtime.
fn walk_and_seed(
    rt: &tokio::runtime::Runtime,
    session: &Arc<b2_client::session::B2Session>,
    bucket_id: &str,
    prefix: &str,
) -> app_core::browse::FolderListing {
    let session = Arc::clone(session);
    let bucket_id = bucket_id.to_string();
    let prefix = prefix.to_string();
    let rt = rt.handle().clone();
    app_core::db::shared_db()
        .with(|db| {
            let closure_bucket = bucket_id.clone();
            let closure_prefix = prefix.clone();
            app_core::browse::list_folder(
                db,
                &bucket_id,
                &prefix,
                true,
                move |start: Option<String>| {
                    let page = rt
                        .block_on(session.list_file_names(
                            &closure_bucket,
                            &b2_client::types::files::ListFilesParams {
                                start_file_name: start,
                                start_file_id: None,
                                max_file_count: Some(100),
                                prefix: Some(closure_prefix.clone()),
                            },
                        ))
                        .map_err(|e| e.to_string())
                        .map_err(|msg| app_core::browse::BrowseError::Listing {
                            status: None,
                            code: "walk-page-failed".into(),
                            message: msg,
                        })?;
                    let entries = page
                        .files
                        .iter()
                        .map(|f| app_core::browse::WalkEntry {
                            key: f.file_name.clone(),
                            file_id: f.file_id.clone(),
                            content_length: f.content_length,
                            content_sha1: f.content_sha1.clone(),
                            content_type: f.content_type.clone(),
                            upload_timestamp: f.upload_timestamp,
                            action: None,
                        })
                        .collect();
                    Ok(app_core::browse::WalkPage {
                        entries,
                        next_file_name: page.next_file_name.clone(),
                    })
                },
            )
        })
        .expect("browse walk seeds cache")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    let flags = parse_flags();

    let have_creds = std::env::var("B2_KEY_ID").is_ok()
        && std::env::var("B2_APP_KEY").is_ok()
        && std::env::var("B2_BUCKET_ID").is_ok();
    if !have_creds {
        println!("{mode}: SKIP — no B2 creds in env");
        return;
    }
    let key_id = std::env::var("B2_KEY_ID").unwrap();
    let app_key = std::env::var("B2_APP_KEY").unwrap();
    let bucket_id = std::env::var("B2_BUCKET_ID").unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("example runtime");
    let session = Arc::new(
        rt.block_on(b2_client::session::B2Session::authorize(&key_id, &app_key))
            .expect("authorize"),
    );

    match mode.as_str() {
        // ----------------------------------------------------------------
        "phase0-dir" => {
            let tree = flags
                .src
                .clone()
                .unwrap_or_else(|| PathBuf::from("var/run/20261207/copy-leg/tree"));
            let tree = std::fs::canonicalize(&tree).expect("tree root resolves");
            let files = build_tree(&tree);
            assert_eq!(files.len(), DIR_TREE_FILES, "tree shape");

            let engine = engine(false);
            let conn = engine.attach_session(Arc::clone(&session));
            let batch = engine
                .enqueue_upload_directory(conn, bucket_id.clone(), &tree, PREFIX)
                .expect("directory batch enqueued");
            println!("DIR-ENQUEUED batch={batch} children={}", files.len());

            // Kill evidence: the BIG child mid-parts (≥2 durable receipts)
            // with at least one small child already settled — the exact
            // claimed-mixed-with-settled half-batch the repair law covers.
            let kids = engine
                .batch_child_snapshots(batch)
                .expect("batch children visible");
            assert_eq!(kids.len(), files.len(), "child count");
            let big = kids
                .iter()
                .max_by_key(|s| s.bytes_total)
                .expect("big child")
                .id;
            wait_durable_completed(big, 2);
            let done = engine
                .batch_child_snapshots(batch)
                .unwrap_or_default()
                .iter()
                .filter(|s| s.state == JobState::Done)
                .count();
            assert!(
                done >= 1,
                "at least one small child settled before the kill (got {done})"
            );
            println!("KILL-ARMED-DIR batch={batch} big_job={big} done_children={done} parts>=2");
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }

        // ----------------------------------------------------------------
        "phase1-dir" => {
            let engine = engine(true);
            engine.attach_session(Arc::clone(&session));

            // Registry repair law (T016 slice 3, LIVE): the batch survives
            // process death — settled children stay Done, the rest re-enqueue
            // from the persisted specs, nothing silently shrinks.
            let batches = engine.batch_snapshots();
            assert_eq!(1, batches.len(), "one persisted batch: {:?}", batches);
            let batch = batches[0].id;
            let kids = engine
                .batch_child_snapshots(batch)
                .expect("children restored from registry");
            assert_eq!(kids.len(), DIR_TREE_FILES, "repaired child count");
            let requeued = engine.resume_batch(batch) + engine.retry_batch_failed(batch);
            assert!(
                requeued > 0,
                "resume_batch requeues Paused children; retry_batch_failed requeues Failed ones (a leg interrupted by a FAILED child needs the retry law — completed parts are never re-sent)"
            );
            println!("DIR-RESUMED batch={batch} requeued={requeued}");

            for kid in engine.batch_child_snapshots(batch).expect("children") {
                let snap = wait_settled(&engine, kid.id);
                assert!(
                    snap.state == JobState::Done,
                    "every child completes: {:?} {:?}",
                    snap.state,
                    snap.outcome
                );
            }

            // Wire truth: all keys list under the prefix (no shrink), and
            // the small children hold the exact pattern bytes.
            let listing = rt
                .block_on(session.list_file_names(
                    &bucket_id,
                    &b2_client::types::files::ListFilesParams {
                        start_file_name: None,
                        start_file_id: None,
                        max_file_count: Some(100),
                        prefix: Some(PREFIX.to_string()),
                    },
                ))
                .expect("listing after batch");
            assert_eq!(
                listing.files.len(),
                DIR_TREE_FILES,
                "every child visible remotely"
            );
            for (idx, size) in SMALL_BYTES.iter().enumerate() {
                let remote_key = format!("{PREFIX}small-{idx}.bin");
                let row = listing
                    .files
                    .iter()
                    .find(|f| f.file_name == remote_key)
                    .unwrap_or_else(|| panic!("{remote_key} listed"));
                assert_eq!(row.content_length as u64, *size, "{remote_key} length");
                let file_id = row.file_id.clone();
                let got = rt
                    .block_on(session.download_file_by_id(&file_id))
                    .expect("small download");
                assert_eq!(
                    hex::encode(Sha1::digest(&got.bytes)),
                    pattern_sha1(*size),
                    "{remote_key} byte-exact across kill → repair → resume"
                );
            }
            println!("PHASE1-DIR OK — registry repaired, batch completed, smalls verified");
        }

        // ----------------------------------------------------------------
        "phase0-copy" => {
            // Fresh listing through the browse layer — the cache-serve data
            // path `enqueue_copy_file` enforces (freshness + cached row).
            let listing = walk_and_seed(&rt, &session, &bucket_id, PREFIX);
            let source = listing
                .files
                .iter()
                .find(|f| f.content_length == BIG_BYTES)
                .unwrap_or_else(|| {
                    panic!(
                        "big source in the folder view: {} files",
                        listing.files.len()
                    )
                });

            let engine = engine(true);
            let conn = engine.attach_session(Arc::clone(&session));
            let dest = flags
                .dest
                .clone()
                .unwrap_or_else(|| format!("copy-target.{}.bin", stamp()));
            let job_id = engine
                .enqueue_copy_file(
                    conn,
                    bucket_id.clone(),
                    source.file_id.clone(),
                    source.key.clone(),
                    format!("{PREFIX}{dest}"),
                )
                .expect(">5 GB source routes CopyLarge");
            println!("COPY-ENQUEUED job={job_id} dest={PREFIX}{dest}");

            wait_durable_completed(job_id, 2);
            println!(
                "KILL-ARMED-COPY job={job_id} slices>=2 len={}",
                source.content_length
            );
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }

        // ----------------------------------------------------------------
        "phase1-copy" => {
            let ledger = ledger_json();
            let rows: Vec<serde_json::Value> =
                serde_json::from_str(&ledger).expect("ledger parses");
            let entry = rows.first().expect("one unfinished CopyLarge row");
            let job_id = entry["job_id"].as_u64().expect("job id");
            let dest = entry["remote_key"].as_str().expect("dest key").to_owned();
            let parts = entry["parts_sent"].as_u64().unwrap_or(0);
            assert!(parts >= 2, "durable slice receipts on record");

            let engine = engine(true);
            engine.attach_session(Arc::clone(&session));
            let snap = engine
                .snapshot(job_id)
                .expect("recovered CopyLarge visible");
            assert_eq!(
                JobState::Paused,
                snap.state,
                "shell recovers Paused: {:?} {:?}",
                snap.state,
                snap.outcome
            );
            // Resume-at-first-non-absorbed-slice law (slice 2, LIVE): the
            // absorbed slices are NOT re-copied — durable parts carry.
            println!(
                "COPY-RECOVERED job={job_id} bytes_done={} parts={parts} — resuming",
                snap.bytes_done
            );
            assert!(engine.resume(job_id), "paused CopyLarge resumes");
            let settled = wait_settled(&engine, job_id);
            assert!(
                settled.state == JobState::Done,
                "CopyLarge completes after resume: {:?} {:?}",
                settled.state,
                settled.outcome
            );

            // Destination truth on the wire: exact length. (Server-side
            // copy parts are byte-identical by B2 construction; the small
            // files of PASS A carry the byte-exact proof of the batch path.)
            let listing = rt
                .block_on(session.list_file_names(
                    &bucket_id,
                    &b2_client::types::files::ListFilesParams {
                        start_file_name: None,
                        start_file_id: None,
                        max_file_count: Some(10),
                        prefix: Some(dest.clone()),
                    },
                ))
                .expect("destination listing");
            let dest_row = listing
                .files
                .iter()
                .find(|f| f.file_name == dest)
                .expect("copy destination listed");
            assert_eq!(
                dest_row.content_length as u64, BIG_BYTES,
                "destination length equals the source length"
            );
            println!(
                "PHASE1-COPY OK — killed mid-slices, resumed at first non-absorbed slice, finished"
            );
        }

        // ----------------------------------------------------------------
        "sweep" => {
            let report = sweep_wire(&rt, &session, &bucket_id);
            let ledger = ledger_json();
            println!("SWEEP {report}ledger={ledger}");
        }

        // ----------------------------------------------------------------
        "inspect" => {
            println!("LEDGER {}", ledger_json());
            let batches: Vec<String> = app_core::db::shared_db()
                .with_sql(|db| {
                    let conn = db.conn().map_err(|_| rusqlite::Error::InvalidQuery)?;
                    let mut stmt =
                        conn.prepare("SELECT batch_id, kind, state FROM transfer_batches")?;
                    let rows = stmt.query_map([], |r| {
                        Ok(format!(
                            "batch={} kind={} state={}",
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?
                        ))
                    })?;
                    rows.collect::<Result<Vec<_>, _>>()
                })
                .unwrap_or_default();
            println!("BATCHES {}", batches.join(","));
        }

        other => {
            eprintln!("unknown mode: {other}");
            std::process::exit(2);
        }
    }
}
