//! T011 slice-3 kill-test harness (D2 live proof): the real transport
//! uploads a multipart file, the RUNNER kills the process once enough part
//! receipts are durable (the engine is parked Paused at a part boundary —
//! nothing in flight, every durable receipt already on disk), and a fresh
//! process recovers the shell, reconciles at attach (slice-2 sweep), and
//! either resumes to completion (sha1-verified bytes land back on disk) or
//! enforces the dead-claim/orphan laws live.
//!
//! Headless (D2): no UI, no bridge. The app DB is a THROWAWAY `app.db` —
//! the runner points `XDG_DATA_HOME` at a per-pass directory, so the REAL
//! `shared_db()` path (the same `DbCheckpoints`/`DbHistory` the app uses)
//! lands there and only there.
//!
//! Modes (wire modes skip cleanly without creds — CI-safe):
//!   phase0-disk — multipart from disk; parked Paused printing
//!                 `KILL-ARMED …` once `--kill-after` part receipts are
//!                 durably persisted (the runner SIGKILLs on the marker)
//!   phase0-ram  — multipart from memory (structurally unresumable); same
//!                park law (the interrupted-row pass)
//!   inspect     — one JSON array of unfinished ledger rows (no wire)
//!   sweep       — delete every `{PREFIX}*` version from the bucket (the
//!                 runner's EXIT-trap cleaner for failed passes)
//!   phase-cancel— direct wire cancel of the persisted file id (the
//!                 "bucket no longer lists it" dead-claim setup)
//!   phase1-resume         — recover → attach sweep (spares the owned
//!                           shell) → resume → finish → download-verify →
//!                           delete → clean sweep
//!   phase1-orphan         — recover (interrupt loud) → attach sweep
//!                           cancels the orphan → prove wire absence
//!   phase1-dead           — recover (Paused) → attach sweep flips the
//!                           dead claim Failed loud → prove rows cleared
//!
//! Sweep law (same as T008/T010 live proof): names under the
//! `t011-kill-live-` prefix are swept BEFORE and AFTER every pass; a
//! leftover is failure evidence.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha1::{Digest, Sha1};

use app_core::engine::{
    BudgetConfig, Budgets, CheckpointPayload, DbCheckpoints, DbHistory, EngineHandle, JobSpec,
    JobState, PartSlice, PayloadSource, RecoveryAction, RetryPolicy,
};
use app_core::transport::{Connections, TransportExecutor};

const PREFIX: &str = "t011-kill-live-";
const MIB: u64 = 1024 * 1024;
/// Part uploads of a 1 GB resume run take minutes; `settled`'s 12 s window
/// is a small-job helper, not this harness's clock.
const PHASE_TIMEOUT: Duration = Duration::from_secs(1200);

/// Write `size` bytes of the deterministic pattern (`i % 251`) to `path` in
/// 1 MiB chunks (a 1 GB source is never fully in RAM), hashing as we go.
/// Returns the whole-file sha1.
fn write_pattern_source(path: &std::path::Path, size: u64) -> String {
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

/// Re-hash the pattern file from disk (verifies what the RESUME pass will
/// verify against — the bytes as they exist before any upload).
fn pattern_sha1(path: &std::path::Path) -> String {
    use std::io::Read;
    let mut hasher = Sha1::new();
    let mut file = std::fs::File::open(path).expect("source readable");
    let mut chunk = vec![0u8; MIB as usize];
    loop {
        let did = file.read(&mut chunk).expect("source read");
        if did == 0 {
            break;
        }
        hasher.update(&chunk[..did]);
    }
    hex::encode(hasher.finalize())
}

fn pattern_bytes(size: u64) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}

/// Delete every unfinished AND finished `{PREFIX}*` version. Returns what
/// was cleaned — a non-empty pre-sweep means an earlier pass crashed and is
/// made visible + repaired BEFORE this one starts.
async fn sweep_wire(
    session: Arc<b2_client::session::B2Session>,
    bucket_id: &str,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut deleted_unfinished = Vec::new();
    for file in session
        .list_unfinished_files_all(bucket_id)
        .await
        .map_err(|e| e.to_string())?
    {
        if file.file_name.starts_with(PREFIX) {
            session
                .cancel_large_file(&file.file_id)
                .await
                .map_err(|e| e.to_string())?;
            deleted_unfinished.push(file.file_name);
        }
    }
    let mut deleted_finished = Vec::new();
    let mut start: Option<String> = None;
    loop {
        let page = session
            .list_file_names(
                bucket_id,
                &b2_client::types::files::ListFilesParams {
                    start_file_name: start,
                    start_file_id: None,
                    max_file_count: Some(100),
                    prefix: Some(PREFIX.to_string()),
                },
            )
            .await
            .map_err(|e| e.to_string())?;
        if page.files.is_empty() {
            break;
        }
        for file in &page.files {
            session
                .delete_file_version(&file.file_id, &file.file_name)
                .await
                .map_err(|e| e.to_string())?;
            deleted_finished.push(file.file_name.clone());
        }
        match page.next_file_name {
            Some(next) => start = Some(next),
            None => break,
        }
    }
    Ok((deleted_unfinished, deleted_finished))
}

/// Unfinished wire files under the prefix: (file_id, file_name) — the
/// reconcile evidence lane (the listing itself is bucket-wide; the prefix
/// filter is the client's own concern, same as the GUI-shaped listing).
async fn unfinished_under_prefix(
    session: Arc<b2_client::session::B2Session>,
    bucket_id: &str,
    prefix: &str,
) -> Result<Vec<(String, String)>, String> {
    Ok(session
        .list_unfinished_files_all(bucket_id)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|f| f.file_name.starts_with(prefix))
        .map(|f| (f.file_id, f.file_name))
        .collect())
}

/// The unfinished ledger rows as ONE compact JSON string.
fn ledger_json() -> Result<String, String> {
    app_core::db::shared_db()
        .with(|db| db.load_unfinished_jobs())
        .map_err(|e| e.to_string())
        .map(|rows| {
            let lines: Vec<String> = rows
                .iter()
                .map(|(record, payload)| {
                    let payload = payload.as_deref().unwrap_or("null");
                    format!(
                        "{{\"job_id\":{},\"local_path\":\"{}\",\"remote_key\":\"{}\",\"parts_sent\":{},\"parts_total\":{},\"payload\":{}}}",
                        record.job_id,
                        record.local_path.replace('\\', "/"),
                        record.remote_key,
                        record.parts_sent,
                        record.parts_total,
                        payload,
                    )
                })
                .collect();
            format!("[{}]", lines.join(","))
        })
}

fn ledger_parsed() -> Result<Vec<serde_json::Value>, String> {
    let raw = ledger_json()?;
    Ok(serde_json::from_str(&raw).expect("ledger json parses"))
}

/// Settled-state wait with the phase clock (not `settled`'s 12 s helper).
async fn wait_settled<E: app_core::engine::TransferOpExecutor>(
    engine: &EngineHandle<E>,
    job_id: u64,
    timeout: Duration,
) -> app_core::engine::JobSnapshot {
    let start = std::time::Instant::now();
    loop {
        let snap = engine.snapshot(job_id).expect("job visible");
        if matches!(snap.state, JobState::Done | JobState::Failed) {
            return snap;
        }
        assert!(
            start.elapsed() < timeout,
            "job never settled: {:?}",
            snap.state
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Poll until the DURABLE checkpoint payload carries `want` completed part
/// receipts (the kill must never land before durability — db poll, never
/// the in-memory snapshot alone).
fn wait_durable_completed(job_id: u64, want: usize, timeout: Duration) -> CheckpointPayload {
    let start = std::time::Instant::now();
    loop {
        let payload = app_core::db::shared_db()
            .with(|db| db.read_checkpoint(job_id))
            .expect("checkpoint poll");
        let parsed = match payload {
            // The initial persist lands in the job task shortly after
            // enqueue — a poll racing it finds no row yet, not a failure.
            None => {
                assert!(start.elapsed() < timeout, "checkpoint row never appeared");
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            Some(p) => CheckpointPayload::from_json(&p).expect("payload parses"),
        };
        let large = parsed.large.as_ref().expect("multipart payload");
        if large.completed.len() >= want && large.file_id.as_ref().is_some_and(|f| !f.is_empty()) {
            return parsed;
        }
        assert!(
            start.elapsed() < timeout,
            "durable receipts never reached {want}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The `transfer_history` table read (write-only seam elsewhere; the kill
/// test's asserts need the rows back).
fn history_rows(job_id: u64) -> Vec<(String, Option<String>)> {
    app_core::db::shared_db()
        .with_sql(|db| {
            let conn = db.conn().map_err(|_| rusqlite::Error::InvalidQuery)?;
            let mut stmt =
                conn.prepare("SELECT outcome, error FROM transfer_history WHERE job_id = ?1")?;
            let mut rows = stmt.query([job_id])?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                out.push((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?));
            }
            Ok::<_, rusqlite::Error>(out)
        })
        .expect("history readable")
}

/// Flags: --db-dir D --name N --part-mib N --parts N --kill-after N --src S
struct Flags {
    name: Option<String>,
    part_mib: Option<u64>,
    parts: Option<u64>,
    kill_after: Option<usize>,
    src: Option<PathBuf>,
}

fn parse_flags() -> Flags {
    let mut it = std::env::args().skip(2);
    let mut flags = Flags {
        name: None,
        part_mib: None,
        parts: None,
        kill_after: None,
        src: None,
    };
    while let Some(arg) = it.next() {
        let mut next = || {
            it.next()
                .unwrap_or_else(|| panic!("flag {arg} needs a value"))
        };
        match arg.as_str() {
            "--name" => flags.name = Some(next()),
            "--part-mib" => flags.part_mib = Some(next().parse().expect("--part-mib number")),
            "--parts" => flags.parts = Some(next().parse().expect("--parts number")),
            "--kill-after" => flags.kill_after = Some(next().parse().expect("--kill-after number")),
            "--src" => flags.src = Some(PathBuf::from(next())),
            other => panic!("unknown flag {other}"),
        }
    }
    flags
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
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
    let session = Arc::new(
        b2_client::session::B2Session::authorize(&key_id, &app_key)
            .await
            .expect("authorize"),
    );
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let _ = stamp; // name carries it where the runner passes one

    match mode.as_str() {
        // ------------------------------------------------------------------
        "phase0-disk" | "phase0-ram" => {
            let ram = mode == "phase0-ram";
            let name = flags
                .name
                .unwrap_or_else(|| format!("{PREFIX}{stamp}-{mode}.bin"));
            let part_mib = flags.part_mib.unwrap_or(if ram { 5 } else { 100 });
            let parts = flags.parts.unwrap_or(if ram { 3 } else { 10 });
            let kill_after = flags.kill_after.unwrap_or_else(|| parts.min(3) as usize);
            let (deleted_u, deleted_f) = sweep_wire(Arc::clone(&session), &bucket_id)
                .await
                .expect("pre-sweep");
            assert!(
                deleted_u.is_empty() && deleted_f.is_empty(),
                "sweep law: leftovers before the run: {deleted_u:?} {deleted_f:?}"
            );

            // Account limits first (authorize, never hardcoded) — the
            // planner input is clamped to the absolute minimum the wire
            // will accept for a live account.
            let storage = session.storage_api().await;
            println!(
                "ACCOUNT-LIMITS minimum={} recommended={}",
                storage.absolute_minimum_part_size, storage.recommended_part_size
            );
            let part_bytes = (part_mib * MIB).max(storage.absolute_minimum_part_size as u64);
            let total = part_bytes * parts;
            let (source, _src_path): (PayloadSource, Option<PathBuf>) = if ram {
                (PayloadSource::Memory(Arc::new(pattern_bytes(total))), None)
            } else {
                let path = flags
                    .src
                    .unwrap_or_else(|| std::env::temp_dir().join(format!("{name}.src")));
                let sha = write_pattern_source(&path, total);
                println!("SOURCE-SHA1 {sha} path={}", path.display());
                (PayloadSource::File(path.clone()), Some(path))
            };

            // The REAL planner riding the REAL account limits (the same
            // law the facade drives).
            let plan: Vec<PartSlice> = b2_client::large_files::plan_large_parts(
                total,
                storage.absolute_minimum_part_size,
                part_bytes,
            )
            .expect("plan ok")
            .into_iter()
            .map(|p| PartSlice {
                number: p.part_number,
                offset: p.offset,
                len: p.len,
            })
            .collect();
            assert_eq!(plan.len() as u64, parts, "planner honors the part count");

            let connections = Arc::new(Connections::new());
            connections.register(1, Arc::clone(&session));
            let executor = TransportExecutor::new(Arc::clone(&connections));
            let engine = EngineHandle::start_durable(
                executor,
                Budgets::new(BudgetConfig {
                    global: 2,
                    per_connection: 2,
                }),
                RetryPolicy::default(),
                1024,
                Arc::new(DbHistory),
                Arc::new(DbCheckpoints),
            );
            let job_id = engine.enqueue(JobSpec::UploadLarge {
                connection_id: 1,
                bucket_id: bucket_id.clone(),
                file_name: name.clone(),
                content_type: "application/octet-stream".into(),
                source,
                plan: plan.into(),
                expected_sha1: None,
            });

            // Durable receipts first (db poll), THEN a full engine pause so
            // the kill lands between parts with nothing in flight — the
            // honest guaranteed point for a process-death test.
            let payload = tokio::task::spawn_blocking(move || {
                wait_durable_completed(job_id, kill_after, PHASE_TIMEOUT)
            })
            .await
            .expect("durability poll");
            loop {
                if engine.pause(job_id) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
                assert!(
                    engine.snapshot(job_id).is_some(),
                    "job vanished before pause landed"
                );
            }
            let deadline = std::time::Instant::now() + Duration::from_secs(120);
            loop {
                let snap = engine.snapshot(job_id).expect("job visible");
                if snap.state == JobState::Paused {
                    break;
                }
                assert!(std::time::Instant::now() < deadline, "never paused");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let file_id = payload
                .large
                .as_ref()
                .and_then(|l| l.file_id.clone())
                .expect("wire file id durable");
            println!(
                "KILL-ARMED job_id={job_id} file_id={file_id} completed={} parts={parts} name={name} bytes_done={}",
                payload.large.as_ref().unwrap().completed.len(),
                engine.snapshot(job_id).unwrap().bytes_done
            );
            // Park — death comes from the runner (SIGKILL, never graceful).
            loop {
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        }

        // ------------------------------------------------------------------
        "sweep" => {
            let (u, f) = sweep_wire(Arc::clone(&session), &bucket_id)
                .await
                .expect("sweep");
            println!("SWEEP unfinished={u:?} finished={f:?}");
        }

        // ------------------------------------------------------------------
        "inspect" => {
            println!("LEDGER {}", ledger_json().expect("rows"));
        }

        // ------------------------------------------------------------------
        "phase-cancel" => {
            let entry = ledger_parsed()
                .expect("ledger readable")
                .into_iter()
                .next()
                .expect("one unfinished row");
            let file_id = entry["payload"]["large"]["file_id"]
                .as_str()
                .expect("wire file id on record")
                .to_owned();
            session
                .cancel_large_file(&file_id)
                .await
                .expect("wire cancel ok");
            println!("PHASE-CANCEL cancelled file_id={file_id}");
        }

        // ------------------------------------------------------------------
        "phase1-resume" => {
            let entry = ledger_parsed()
                .expect("ledger readable")
                .into_iter()
                .next()
                .expect("one unfinished row");
            let job_id = entry["job_id"].as_u64().expect("job id");
            let src_path = PathBuf::from(entry["local_path"].as_str().expect("local path"));
            let remote = entry["remote_key"].as_str().expect("remote key").to_owned();
            let src_sha1 = pattern_sha1(&src_path);

            let connections = Arc::new(Connections::new());
            connections.register(1, Arc::clone(&session));
            let executor = TransportExecutor::new(Arc::clone(&connections));
            let (engine, outcomes) = EngineHandle::recover_durable(
                executor,
                Budgets::new(BudgetConfig {
                    global: 2,
                    per_connection: 2,
                }),
                RetryPolicy::default(),
                1024,
                Arc::new(DbHistory),
                Arc::new(DbCheckpoints),
            );
            assert_eq!(outcomes.len(), 1, "one recovery target");
            assert!(
                matches!(outcomes[0].action, RecoveryAction::ResumedAsPaused),
                "disk shell recovers Paused: {:?}",
                outcomes[0].action
            );
            let snap = engine.snapshot(job_id).expect("recovered");
            assert_eq!(snap.state, JobState::Paused);
            println!(
                "RECOVERED bytes_done={} bytes_total={} name={remote}",
                snap.bytes_done, snap.bytes_total
            );

            // Attach-time sweep (slice-2): the owned shell must SURVIVE its
            // own listing — the wire truth is unchanged across the sweep.
            let wire_id = entry["payload"]["large"]["file_id"]
                .as_str()
                .expect("wire id on record")
                .to_owned();
            let before = unfinished_under_prefix(Arc::clone(&session), &bucket_id, &remote)
                .await
                .expect("unfinished before sweep");
            engine.recovery_reconcile(1).await;
            let after = unfinished_under_prefix(Arc::clone(&session), &bucket_id, &remote)
                .await
                .expect("unfinished after sweep");
            assert!(
                before.iter().any(|(id, _)| *id == wire_id),
                "wire file still unfinished before resume: {before:?}"
            );
            assert_eq!(before, after, "owned file spared by the attach sweep");
            println!("RECONCILE spared owned file_id={wire_id}");

            assert!(engine.resume(job_id), "paused shell resumes");
            let settled = wait_settled(&engine, job_id, PHASE_TIMEOUT).await;
            assert!(
                matches!(settled.state, JobState::Done),
                "resumed multipart completes: {:?} {:?}",
                settled.state,
                settled.outcome
            );
            println!(
                "RESUMED-DONE attempts={} bytes={}",
                settled.attempts, settled.bytes_done
            );

            // Download-verify: the bytes B2 holds hash-equal the source.
            let listing = session
                .list_file_names(
                    &bucket_id,
                    &b2_client::types::files::ListFilesParams {
                        start_file_name: None,
                        start_file_id: None,
                        max_file_count: Some(10),
                        prefix: Some(remote.clone()),
                    },
                )
                .await
                .expect("listing after finish");
            let file_id = listing
                .files
                .iter()
                .find(|f| f.file_name == remote)
                .expect("finished file visible")
                .file_id
                .clone();
            let destination = std::env::temp_dir().join(format!("{remote}.verified"));
            // Large-file law (T008): B2 transport reports sha1 "none" for
            // parts-assembled files — engine download integrity (T004) can
            // never pass on one, so the CLIENT owns assembled-hash
            // verification. Download through the real session, then hash
            // the landed bytes against the source.
            let downloaded = session
                .download_file_by_id(&file_id)
                .await
                .expect("download through the real transport");
            std::fs::write(&destination, &*downloaded.bytes).expect("verified bytes on disk");
            let landed = downloaded.bytes.len() as u64;
            assert_eq!(landed, snap.bytes_total, "disk length == plan total");
            let landed_sha1 = pattern_sha1(&destination);
            assert_eq!(
                landed_sha1, src_sha1,
                "resumed bytes are byte-exact end to end (kill → durable receipts → resume → B2 → download)"
            );
            std::fs::remove_file(&destination).unwrap();

            // Clean close: finished version deleted, wire swept, db clear.
            session
                .delete_file_version(&file_id, &remote)
                .await
                .expect("delete finished version");
            let (left_u, left_f) = sweep_wire(Arc::clone(&session), &bucket_id)
                .await
                .expect("post-sweep");
            assert!(left_u.is_empty() && left_f.is_empty(), "sweep law");
            assert_eq!(
                ledger_json().unwrap(),
                "[]",
                "settled job leaves no resume state"
            );
            println!("PHASE1-RESUME OK — kill→recover→resume→complete→verify all live");
            let _ = std::fs::remove_file(&src_path);
        }

        // ------------------------------------------------------------------
        "phase1-orphan" => {
            let entry = ledger_parsed()
                .expect("ledger readable")
                .into_iter()
                .next()
                .expect("one unfinished row (interrupted pass)");
            let job_id = entry["job_id"].as_u64().expect("job id");
            let remote = entry["remote_key"].as_str().expect("remote key").to_owned();
            let wire_id = entry["payload"]["large"]["file_id"]
                .as_str()
                .expect("wire file id on record")
                .to_owned();

            let connections = Arc::new(Connections::new());
            connections.register(1, Arc::clone(&session));
            let executor = TransportExecutor::new(Arc::clone(&connections));
            let (engine, outcomes) = EngineHandle::recover_durable(
                executor,
                Budgets::new(BudgetConfig {
                    global: 2,
                    per_connection: 2,
                }),
                RetryPolicy::default(),
                1024,
                Arc::new(DbHistory),
                Arc::new(DbCheckpoints),
            );
            let RecoveryAction::Interrupted { reason } = &outcomes[0].action else {
                panic!("memory payloads cannot resume: {:?}", outcomes[0].action);
            };
            assert!(reason.contains("in-memory payload"), "{reason}");
            assert!(
                engine.snapshot(job_id).is_none(),
                "interrupted rows never map"
            );

            let before = unfinished_under_prefix(Arc::clone(&session), &bucket_id, &remote)
                .await
                .expect("unfinished before sweep");
            assert!(
                before.iter().any(|(id, _)| *id == wire_id),
                "the interrupted pass leaves its wire file: {before:?} vs {wire_id}"
            );
            engine.recovery_reconcile(1).await;
            let after = unfinished_under_prefix(Arc::clone(&session), &bucket_id, &remote)
                .await
                .expect("unfinished after sweep");
            assert!(
                !after.iter().any(|(id, _)| *id == wire_id),
                "the attach sweep cancels the orphan wire file: {after:?}"
            );
            let history = history_rows(job_id);
            assert_eq!(history.len(), 1, "interrupt history row recorded once");
            assert_eq!(history[0].0, "failed");
            assert_eq!(ledger_json().unwrap(), "[]", "rows cleared at interrupt");
            println!("PHASE1-ORPHAN OK — sweep cancelled orphan {wire_id}; history failed-loud");
        }

        // ------------------------------------------------------------------
        "phase1-dead" => {
            let entry = ledger_parsed()
                .expect("ledger readable")
                .into_iter()
                .next()
                .expect("one unfinished row");
            let job_id = entry["job_id"].as_u64().expect("job id");
            let src_path = PathBuf::from(entry["local_path"].as_str().expect("local path"));
            let wire_id = entry["payload"]["large"]["file_id"]
                .as_str()
                .expect("wire file id on record")
                .to_owned();

            let connections = Arc::new(Connections::new());
            connections.register(1, Arc::clone(&session));
            let executor = TransportExecutor::new(Arc::clone(&connections));
            let (engine, outcomes) = EngineHandle::recover_durable(
                executor,
                Budgets::new(BudgetConfig {
                    global: 2,
                    per_connection: 2,
                }),
                RetryPolicy::default(),
                1024,
                Arc::new(DbHistory),
                Arc::new(DbCheckpoints),
            );
            assert!(
                matches!(outcomes[0].action, RecoveryAction::ResumedAsPaused),
                "disk shell with wire state recovers Paused: {:?}",
                outcomes[0].action
            );
            assert_eq!(engine.snapshot(job_id).unwrap().state, JobState::Paused);

            // The wire file was already cancelled (phase-cancel) — the
            // sweep cannot list it: dead claim fails LOUD.
            engine.recovery_reconcile(1).await;
            let snap = engine.snapshot(job_id).expect("failed job stays visible");
            assert_eq!(snap.state, JobState::Failed);
            let outcome_text = format!("{:?}", snap.outcome);
            assert!(
                outcome_text.contains("server state gone") && outcome_text.contains(&wire_id),
                "dead-claim reason names the vanished wire state: {outcome_text}"
            );
            let history = history_rows(job_id);
            assert_eq!(history.len(), 1, "one failed history row");
            assert_eq!(history[0].0, "failed");
            assert_eq!(
                ledger_json().unwrap(),
                "[]",
                "both rows cleared at the flip"
            );
            println!("PHASE1-DEAD OK — dead-claim flipped Failed loud; rows cleared");
            let _ = std::fs::remove_file(&src_path);
        }

        other => {
            eprintln!("unknown mode: {other}");
            std::process::exit(2);
        }
    }
}
