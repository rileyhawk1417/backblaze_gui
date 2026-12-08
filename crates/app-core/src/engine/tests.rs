//! Engine tests (T010 slice 1) — fake executors only (client-agnostic law).
//!
//! Concurrency is made exactly observable with a gate wave: every
//! `execute()` awaits one semaphore permit, so the test releases ops in
//! waves and "running" counts are deterministic — no sleeps-in-the-assert,
//! timeout waits are only used for NEGATIVE cap assertions.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha1::{Digest, Sha1};
use tokio::sync::watch;

use crate::ConnectionError;
use crate::engine::{BudgetConfig, Budgets};
use crate::engine::{
    DeleteTarget, EngineHandle, JobSpec, OpFuture, OpReceipt, PartSlice, PayloadSource,
    ProgressReporter, RetryPolicy, TransferEvent, TransferHistory, TransferOp, TransferOpExecutor,
    TransferSummary, UnfinishedFile,
};

const DOWNLOAD_BODY: &[u8] = b"engine-fake-download-body";

fn sha1_hex(data: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn upload_spec(connection: u64, name: &str, payload: &[u8]) -> JobSpec {
    JobSpec::Upload {
        connection_id: connection,
        bucket_id: "bucket".into(),
        file_name: name.into(),
        content_type: "application/octet-stream".into(),
        source: PayloadSource::Memory(Arc::new(payload.to_vec())),
        expected_sha1: Some(sha1_hex(payload)),
    }
}

fn download_spec(connection: u64, name: &str, expected_sha1: String) -> JobSpec {
    JobSpec::Download {
        connection_id: connection,
        bucket_id: "bucket-test".into(),
        file_id: format!("4_{name}"),
        file_name: name.into(),
        expected_sha1,
        destination: None,
    }
}

// ------------------------------------------------------------------ fake

#[derive(Clone)]
struct Fake {
    shared: Arc<FakeShared>,
}

/// Per-call plan: `Some(err)` → the op fails with that error; exhausted
/// list → success. Success receipts are built from the op (sha1 correct).
struct FakeShared {
    /// Turnstile: op with started-index N parks until `released > N`.
    /// Unlike a semaphore this does NOT recycle permits — one `release(n)`
    /// lets exactly the next n started ops through, which is what the
    /// sequential multipart flow needs (a semaphore's returned permit would
    /// let later parts pass for free).
    released: (watch::Sender<u32>, watch::Receiver<u32>),
    entered: AtomicU64,
    /// Payloads the fake was handed, in arrival order — disk-source tests
    /// assert the engine reads and sends the file's bytes.
    payloads: Mutex<Vec<Arc<Vec<u8>>>>,
    /// Per-part-number byte totals handed over, last write wins (finish
    /// receipt's size; a retried part replaces its earlier entry instead of
    /// accumulating double).
    part_bytes: Mutex<Vec<(u32, u64)>>,
    /// Finished sha1 arrays per b2_finish_large_file, in arrival order.
    finish_arrays: Mutex<Vec<Vec<String>>>,
    /// Start-large-file ids minted, in arrival order (fake 4_z ids).
    minted_ids: Mutex<Vec<String>>,
    plans: Mutex<Vec<ConnectionError>>,
    started: Mutex<Vec<(u64, String)>>,
    calls: AtomicU32,
    running: AtomicU64,
    next_id: AtomicU64,
    /// Part-local progress folds the fake fired for UploadPart ops —
    /// (folded byte count, started tag), in arrival order.
    reports: Mutex<Vec<(u64, String)>>,
    /// Unfinished-bucket listings the fake answers ListUnfinishedFiles
    /// with — keyed (connection_id, bucket_id); an unseeded call lists
    /// nothing (empty page).
    unfinished_listings: Mutex<HashMap<(u64, String), Vec<UnfinishedFile>>>,
    /// Source versions the fake deleted via DeleteFile, in arrival order —
    /// CopyMove sequencing tests assert the delete rides AFTER the copy.
    copied_source_ids: Mutex<Vec<(String, String)>>,
}

impl Fake {
    fn new(plans: Vec<ConnectionError>) -> Fake {
        Fake {
            shared: Arc::new(FakeShared {
                released: watch::channel(0),
                entered: AtomicU64::new(0),
                payloads: Mutex::new(Vec::new()),
                part_bytes: Mutex::new(Vec::new()),
                finish_arrays: Mutex::new(Vec::new()),
                minted_ids: Mutex::new(Vec::new()),
                plans: Mutex::new(plans),
                started: Mutex::new(Vec::new()),
                calls: AtomicU32::new(0),
                running: AtomicU64::new(0),
                next_id: AtomicU64::new(1),
                reports: Mutex::new(Vec::new()),
                unfinished_listings: Mutex::new(HashMap::new()),
                copied_source_ids: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Ops past budget acquisition, inside the executor right now.
    fn running(&self) -> u64 {
        self.shared.running.load(Ordering::SeqCst)
    }

    fn calls(&self) -> u32 {
        self.shared.calls.load(Ordering::SeqCst)
    }

    fn started_connections(&self) -> Vec<u64> {
        self.shared
            .started
            .lock()
            .expect("fake: started lock")
            .iter()
            .map(|(c, _)| *c)
            .collect()
    }

    /// Source versions the fake deleted (CopyMove delete-leg probes).
    fn copied_source_ids(&self) -> Vec<(String, String)> {
        self.shared
            .copied_source_ids
            .lock()
            .expect("fake: copied ids")
            .clone()
    }

    /// Op tags in arrival order — the op-stream trace (start/part/finish/
    /// cancel sequence) is the observable for multipart ordering laws.
    fn started_tags(&self) -> Vec<String> {
        self.shared
            .started
            .lock()
            .expect("fake: started lock")
            .iter()
            .map(|(_, t)| t.clone())
            .collect()
    }

    /// Seed the per-part byte table the fake's finish receipt computes
    /// from — needed when a RESUMED job's executor never sees earlier
    /// parts (the recovered shell carries their receipts): the finish
    /// echoes the real whole-file size, which the engine plans against.
    fn seed_part_bytes(&self, seeds: &[(u32, u64)]) {
        let mut parts = self.shared.part_bytes.lock().expect("fake: part bytes");
        for (number, bytes) in seeds {
            match parts.iter_mut().find(|(n, _)| n == number) {
                Some(entry) => entry.1 = *bytes,
                None => parts.push((*number, *bytes)),
            }
        }
    }

    fn finish_arrays(&self) -> Vec<Vec<String>> {
        self.shared
            .finish_arrays
            .lock()
            .expect("fake: finish arrays lock")
            .clone()
    }

    /// Let exactly `n` more started ops through the turnstile.
    fn release(&self, n: usize) {
        let current = *self.shared.released.1.borrow();
        let _ = self.shared.released.0.send(current + n as u32);
    }

    /// Stage ONE failure for the next op that pops the plan. LIFO: pushing
    /// mid-flow while an op is parked at the gate targets precisely the op
    /// that runs next (constructor plans keep working for identical lists).
    fn stage_failure(&self, err: ConnectionError) {
        self.shared
            .plans
            .lock()
            .expect("fake: plans lock")
            .push(err);
    }

    /// Seed the unfinished listing a ListUnfinishedFiles call answers with
    /// (T011 slice-2 reconcile tests).
    fn seed_unfinished(&self, connection: u64, bucket: &str, files: Vec<UnfinishedFile>) {
        self.shared
            .unfinished_listings
            .lock()
            .expect("fake: listings lock")
            .insert((connection, bucket.to_owned()), files);
    }

    /// Poll-wait until exactly `n` ops run concurrently. Only real
    /// concurrency produces the count; false = timed out (negative proof).
    /// Async on purpose: `#[tokio::test]` is current-thread by default, so
    /// a blocking `std::thread::sleep` here would starve the engine's own
    /// spawned tasks — the runtime needs this thread free to make progress.
    async fn wait_running(&self, n: u64, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.running() == n {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        false
    }

    /// Poll-wait until at least `target` ops have STARTED overall. Robust
    /// against the running-counter passing through `n` while released ops
    /// finish and the next wave starts (wave ambiguity in `wait_running`).
    async fn wait_started(&self, target: usize, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.started_connections().len() >= target {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        false
    }
}

impl TransferOpExecutor for Fake {
    fn execute(&self, op: TransferOp, progress: ProgressReporter) -> OpFuture {
        let shared = Arc::clone(&self.shared);
        // Each op gets its own turnstile receiver (changed() needs &mut).
        let mut released = shared.released.1.clone();
        Box::pin(async move {
            let (connection, tag) = match &op {
                TransferOp::UploadSmall {
                    connection_id,
                    file_name,
                    payload,
                    ..
                } => {
                    shared
                        .payloads
                        .lock()
                        .expect("fake: payloads")
                        .push(Arc::clone(payload));
                    (
                        *connection_id,
                        format!("upload:{file_name}:{}", payload.len()),
                    )
                }
                TransferOp::DownloadFile {
                    connection_id,
                    file_name,
                    ..
                } => (*connection_id, format!("download:{file_name}")),
                TransferOp::StartLargeFile {
                    connection_id,
                    file_name,
                    ..
                } => {
                    let id = format!("4_zfake{}", shared.next_id.fetch_add(1, Ordering::SeqCst));
                    shared.minted_ids.lock().expect("fake: minted ids").push(id);
                    (*connection_id, format!("start:{file_name}"))
                }
                TransferOp::UploadPart {
                    connection_id,
                    part_number,
                    payload,
                    ..
                } => {
                    shared
                        .payloads
                        .lock()
                        .expect("fake: payloads")
                        .push(Arc::clone(payload));
                    {
                        let mut parts = shared.part_bytes.lock().expect("fake: part bytes");
                        match parts.iter_mut().find(|(n, _)| *n == *part_number) {
                            Some(entry) => entry.1 = payload.len() as u64,
                            None => parts.push((*part_number, payload.len() as u64)),
                        }
                    }
                    (
                        *connection_id,
                        format!("part:{part_number}:{}", payload.len()),
                    )
                }
                TransferOp::FinishLargeFile {
                    connection_id,
                    file_id,
                    part_sha1s,
                } => {
                    shared
                        .finish_arrays
                        .lock()
                        .expect("fake: finish arrays")
                        .push(part_sha1s.clone());
                    (
                        *connection_id,
                        format!("finish:{file_id}:{}", part_sha1s.len()),
                    )
                }
                TransferOp::CancelUpload {
                    connection_id,
                    file_id,
                } => (*connection_id, format!("cancel:{file_id}")),
                TransferOp::ListUnfinishedFiles {
                    connection_id,
                    bucket_id,
                } => (*connection_id, format!("list-unfinished:{bucket_id}")),
                TransferOp::CopyFile {
                    connection_id,
                    source_file_id,
                    dest_file_name,
                } => (
                    *connection_id,
                    format!("copy:{source_file_id}→{dest_file_name}"),
                ),
                // Server-side part copy: the slice size is what the finish
                // total is summed from (mirror the UploadPart bookkeeping,
                // sized by the op's source range since no payload flows).
                TransferOp::CopyPart {
                    connection_id,
                    part_number,
                    source_offset,
                    source_len,
                    ..
                } => {
                    {
                        let mut parts = shared.part_bytes.lock().expect("fake: part bytes");
                        match parts.iter_mut().find(|(n, _)| *n == *part_number) {
                            Some(entry) => entry.1 = *source_len,
                            None => parts.push((*part_number, *source_len)),
                        }
                    }
                    (
                        *connection_id,
                        format!("copypart:{part_number}:{source_offset}+{source_len}"),
                    )
                }
                TransferOp::DeleteFile {
                    connection_id,
                    file_id,
                    file_name,
                } => (*connection_id, format!("delete:{file_id}:{file_name}")),
            };
            shared
                .started
                .lock()
                .expect("fake: started")
                .push((connection, tag));
            shared.calls.fetch_add(1, Ordering::SeqCst);
            shared.running.fetch_add(1, Ordering::SeqCst);
            // Turnstile wait: op N (in started order) passes when released
            // exceeds N — non-recycling, deterministic release semantics.
            let my_index = shared.entered.fetch_add(1, Ordering::SeqCst) as u32;
            while *released.borrow() <= my_index {
                released
                    .changed()
                    .await
                    .expect("fake: released channel closed");
            }
            // An UploadPart op fakes intra-part streaming: fire ONE mid-part
            // fold at half the part size through the engine's display
            // reporter, and record (fold, tag) so tests can pin the exact
            // sequence.
            if let TransferOp::UploadPart {
                part_number,
                payload,
                ..
            } = &op
            {
                let half = (payload.len() / 2) as u64;
                shared
                    .reports
                    .lock()
                    .expect("fake: reports")
                    .push((half, format!("part:{part_number}:{}", payload.len())));
                progress.report(half);
            }
            let plan = shared.plans.lock().expect("fake: plans").pop();
            let receipt = match &op {
                TransferOp::UploadSmall {
                    file_name, payload, ..
                } => Ok::<OpReceipt, String>(OpReceipt::Uploaded {
                    file_id: format!("4_f_{file_name}"),
                    sha1: sha1_hex(payload),
                    bytes: payload.len() as u64,
                }),
                TransferOp::DownloadFile { .. } => Ok(OpReceipt::Downloaded {
                    payload: Arc::new(DOWNLOAD_BODY.to_vec()),
                    sha1: sha1_hex(DOWNLOAD_BODY),
                }),
                TransferOp::StartLargeFile { .. } => {
                    let file_id = shared
                        .minted_ids
                        .lock()
                        .expect("fake: minted ids")
                        .last()
                        .cloned()
                        .expect("fake: start mints an id");
                    Ok(OpReceipt::LargeFileStarted { file_id })
                }
                TransferOp::UploadPart {
                    part_number,
                    payload,
                    ..
                } => Ok(OpReceipt::PartUploaded {
                    part_number: *part_number,
                    sha1: sha1_hex(payload),
                    bytes: payload.len() as u64,
                }),
                TransferOp::FinishLargeFile { file_id, .. } => {
                    let total = shared
                        .part_bytes
                        .lock()
                        .expect("fake: part bytes")
                        .iter()
                        .map(|(_, bytes)| bytes)
                        .sum();
                    Ok(OpReceipt::LargeFileFinished {
                        file_id: file_id.clone(),
                        total_bytes: total,
                    })
                }
                TransferOp::CancelUpload { .. } => Ok(OpReceipt::Cancelled { acknowledged: true }),
                TransferOp::CopyFile { source_file_id, .. } => {
                    // Real-copy law: the receipt echoes the DESTINATION name,
                    // carries a real sha1 (uploads) and the server-side
                    // length — the fake hands a deterministic body.
                    let body = format!("{source_file_id}:copied");
                    Ok(OpReceipt::Copied {
                        file_id: format!("4_fc_{}", shared.next_id.fetch_add(1, Ordering::SeqCst)),
                        sha1: Some(sha1_hex(body.as_bytes())),
                        bytes: body.len() as u64,
                    })
                }
                TransferOp::CopyPart {
                    part_number,
                    source_len,
                    ..
                } => Ok(OpReceipt::PartUploaded {
                    part_number: *part_number,
                    // Server-echo law: a copy_part receipt carries the
                    // server's own digest for a file the engine never held —
                    // a synthetic echo (NOT a payload sha1, which does not
                    // exist for bytes never sent).
                    sha1: format!("echo{part_number}"),
                    bytes: *source_len,
                }),
                TransferOp::DeleteFile {
                    file_id, file_name, ..
                } => {
                    shared
                        .copied_source_ids
                        .lock()
                        .expect("fake: copied ids")
                        .push((file_id.clone(), file_name.clone()));
                    Ok(OpReceipt::Deleted {
                        file_id: file_id.clone(),
                    })
                }
                TransferOp::ListUnfinishedFiles {
                    connection_id,
                    bucket_id,
                } => {
                    let files = shared
                        .unfinished_listings
                        .lock()
                        .expect("fake: listings")
                        .get(&(*connection_id, bucket_id.clone()))
                        .cloned()
                        .unwrap_or_default();
                    Ok(OpReceipt::UnfinishedListed { files })
                }
            };
            shared.running.fetch_sub(1, Ordering::SeqCst);
            match plan {
                Some(err) => Err(err),
                None => receipt.map_err(|e| ConnectionError::InvalidResponse { what: e }),
            }
        })
    }
}

// --------------------------------------------------------------- helpers

fn no_retry() -> RetryPolicy {
    RetryPolicy {
        max_attempts: 1,
        ..RetryPolicy::default()
    }
}

fn test_budgets(global: usize, per_connection: usize) -> Budgets {
    Budgets::new(BudgetConfig {
        global,
        per_connection,
    })
}

fn b2(status: u16, code: &str, retry_after: Option<u64>) -> ConnectionError {
    ConnectionError::B2 {
        status,
        code: code.into(),
        message: "test".into(),
        retry_after,
    }
}

/// Current-thread runtime (`#[tokio::test]` default): enqueue + cancel back
/// to back are ordered before the pump gets polled → deterministic.
async fn wait_state<E: TransferOpExecutor>(
    engine: &EngineHandle<E>,
    job_id: u64,
    state: crate::engine::JobState,
    timeout: Duration,
) -> crate::engine::JobSnapshot {
    let start = Instant::now();
    loop {
        let snap = engine.snapshot(job_id).expect("test: job exists");
        if snap.state == state {
            return snap;
        }
        assert!(start.elapsed() < timeout, "test: never reached {state:?}");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

fn drain(rx: &mut tokio::sync::broadcast::Receiver<Arc<TransferEvent>>) -> Vec<Arc<TransferEvent>> {
    let mut events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        events.push(ev);
    }
    events
}

fn count_retry_scheduled(events: &[Arc<TransferEvent>]) -> Vec<(u32, u64)> {
    events
        .iter()
        .filter_map(|e| match &**e {
            TransferEvent::RetryScheduled {
                attempt, delay_ms, ..
            } => Some((*attempt, *delay_ms)),
            _ => None,
        })
        .collect()
}

// -------------------------------------------------------------- the tests

fn copy_move_spec(connection: u64, name: &str, delete_source: bool) -> JobSpec {
    JobSpec::CopyMove {
        connection_id: connection,
        bucket_id: "bucket-test".into(),
        source_file_id: format!("4_{name}"),
        source_file_name: format!("{name}.txt"),
        dest_file_name: format!("{name}-dest.txt"),
        delete_source,
        expected_sha1: None,
        expected_bytes: None,
    }
}

/// Ordering of started ops for one job (arrival order — the fake pushes
/// tags in wire order; parallel jobs could interleave, so filter).
fn started_tags_containing(fake: &Fake, needle: &str) -> Vec<String> {
    fake.started_tags()
        .into_iter()
        .filter(|tag| tag.contains(needle))
        .collect()
}

#[tokio::test]
async fn move_runs_copy_then_delete_and_copies_first() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(copy_move_spec(1, "mover", true));

    // Drive the turnstile through BOTH legs: copy passes first, then the
    // delete stages only after the copy receipt is absorbed.
    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    fake.release(1);
    assert!(
        fake.wait_started(2, Duration::from_secs(3)).await,
        "delete staged"
    );
    fake.release(1);

    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));

    // The delete leg must ride AFTER the copy (stage-order law: the delete
    // stages only once the copy receipt was absorbed).
    let tags = started_tags_containing(&fake, "mover");
    assert_eq!(tags.len(), 2, "copy+delete both ran: {tags:?}");
    assert!(
        tags[0].starts_with("copy:") && tags[0].contains("mover-dest.txt"),
        "{tags:?}"
    );
    assert!(
        tags[1].starts_with("delete:") && tags[1].contains("mover.txt"),
        "{tags:?}"
    );
}

#[tokio::test]
async fn copy_never_deletes_and_settles_after_one_op() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(copy_move_spec(1, "plaincopy", false));
    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    let tags = started_tags_containing(&fake, "plaincopy");
    assert_eq!(tags.len(), 1, "copy only (no delete leg): {tags:?}");
    assert!(tags[0].starts_with("copy:"));
    assert!(fake.copied_source_ids().is_empty());
}

#[tokio::test]
async fn move_copy_failure_never_deletes_the_source() {
    // The copy (op 1) fails; the delete leg must never stage — the source
    // version is untouched (data-loss toward MORE copies, never fewer).
    let fake = Fake::new(vec![b2(500, "internal_error", None)]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(copy_move_spec(1, "failedmove", true));
    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    fake.release(1); // the copy op hits its planned 500
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(
        matches!(snap.outcome, Some(crate::engine::JobOutcome::Failed(_))),
        "{snap:?}"
    );
    let tags = started_tags_containing(&fake, "failedmove");
    assert_eq!(
        tags.len(),
        1,
        "copy attempted, delete never staged: {tags:?}"
    );
    assert!(tags[0].starts_with("copy:"));
    assert!(fake.copied_source_ids().is_empty());
}

#[tokio::test]
async fn move_delete_leg_runs_only_after_copy_receipt_absorbed() {
    // Gate the copy behind the turnstile and pin the stage order: while the
    // copy is parked, ONLY the copy has started — the delete leg does not
    // stage until the copy receipt is absorbed. Release the copy, watch the
    // delete arrive, release it too.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(copy_move_spec(1, "gated", true));

    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    assert_eq!(
        started_tags_containing(&fake, "gated").len(),
        1,
        "delete must NOT stage before the copy receipt is absorbed"
    );
    fake.release(1);
    assert!(
        fake.wait_started(2, Duration::from_secs(3)).await,
        "delete staged"
    );
    let tags = started_tags_containing(&fake, "gated");
    assert_eq!(tags.len(), 2);
    assert!(
        tags[0].starts_with("copy:") && tags[1].starts_with("delete:"),
        "{tags:?}"
    );
    fake.release(1);

    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(fake.copied_source_ids().len(), 1);
}

#[tokio::test]
async fn move_progress_counts_destination_bytes_only() {
    // bytes_total rides the cache-listed source length (expected_bytes); a
    // copy receipt sets bytes_done absolutely to the server length (small-op
    // absolute law) — never double-counted on retry.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let (_initial, mut rx) = engine.subscribe();
    let spec = JobSpec::CopyMove {
        connection_id: 1,
        bucket_id: "bucket-test".into(),
        source_file_id: "4_sized".into(),
        source_file_name: "sized.txt".into(),
        dest_file_name: "sized-dest.txt".into(),
        delete_source: true,
        expected_sha1: None,
        // Server-side op: the fake's receipt length is the whole truth the
        // engine can know — the size gate is exercised in the integrity
        // tests, not here.
        expected_bytes: None,
    };
    let id = engine.enqueue(spec);
    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    fake.release(1);
    assert!(
        fake.wait_started(2, Duration::from_secs(3)).await,
        "delete staged"
    );
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    let fake_body_len = "4_sized:copied".len() as u64; // the fake's deterministic copy receipt
    let progress: Vec<u64> = drain(&mut rx)
        .into_iter()
        .filter_map(|e| match &*e {
            TransferEvent::Progress { bytes_done, .. } => Some(*bytes_done),
            _ => None,
        })
        .collect();
    // Absolute small-op law: bytes_done mirrors the receipt exactly — a
    // re-copy retry SETS again instead of accumulating.
    assert_eq!(snap.bytes_done, fake_body_len);
    assert_eq!(progress.last(), Some(&fake_body_len));
}

#[tokio::test]
async fn budget_two_connections_progress_without_starvation() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);

    let mut ids = Vec::new();
    for conn in [1u64, 2] {
        for part in 0..2 {
            let spec = upload_spec(conn, &format!("conn{conn}-job{part}"), b"data");
            ids.push(engine.enqueue(spec));
        }
    }

    // Wave 1: exactly 2 running — one per connection (per-conn cap 1).
    assert!(
        fake.wait_running(2, Duration::from_secs(3)).await,
        "wave-1 must reach 2"
    );
    let started = fake.started_connections();
    assert_eq!(started.len(), 2);
    assert!(
        started.contains(&1) && started.contains(&2),
        "wave 1 mixes connections: {started:?}"
    );
    fake.release(2);

    // Wave 2: the other two, again one per connection → BOTH connections
    // got service; neither starved. (Progress-proof by started-count, not
    // the ambiguous running snapshot.)
    assert!(
        fake.wait_started(4, Duration::from_secs(3)).await,
        "wave-2 must start"
    );
    let started = fake.started_connections();
    assert_eq!(started.len(), 4);
    assert_eq!(started.iter().filter(|c| **c == 1).count(), 2);
    assert_eq!(started.iter().filter(|c| **c == 2).count(), 2);
    fake.release(2);

    for id in ids {
        let snap = engine.settled(id).await;
        assert_eq!(snap.state, crate::engine::JobState::Done);
        assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    }
}

#[tokio::test]
async fn per_connection_cap_is_never_exceeded() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 1), no_retry(), 256);

    let mut ids = Vec::new();
    for part in 0..3 {
        ids.push(engine.enqueue(upload_spec(7, &format!("job{part}"), b"data")));
    }

    assert!(fake.wait_running(1, Duration::from_secs(3)).await);
    // NEGATIVE proof: a second op can never start while the first is held.
    assert!(
        !fake.wait_running(2, Duration::from_millis(400)).await,
        "per-connection cap 1 was exceeded"
    );
    fake.release(1);
    assert!(
        fake.wait_running(1, Duration::from_secs(3)).await,
        "job 2 must start alone"
    );
    assert!(fake.running() == 1);
    fake.release(1);
    assert!(
        fake.wait_running(1, Duration::from_secs(3)).await,
        "job 3 must start alone"
    );
    fake.release(1);

    for id in ids {
        assert_eq!(
            engine.settled(id).await.state,
            crate::engine::JobState::Done
        );
    }
    assert_eq!(fake.calls(), 3);
}

#[tokio::test]
async fn global_cap_is_never_exceeded() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 4), no_retry(), 256);

    let ids: Vec<_> = [
        upload_spec(1, "a", b"a"),
        upload_spec(2, "b", b"b"),
        upload_spec(1, "c", b"c"),
    ]
    .into_iter()
    .map(|spec| engine.enqueue(spec))
    .collect();

    assert!(fake.wait_running(1, Duration::from_secs(3)).await);
    assert!(
        !fake.wait_running(2, Duration::from_millis(400)).await,
        "global cap 1 was exceeded"
    );
    // Three waves, one op at a time.
    for _ in 0..3 {
        fake.release(1);
        assert!(
            fake.wait_running(1, Duration::from_secs(3)).await,
            "next op must start"
        );
    }
    for id in ids {
        assert_eq!(
            engine.settled(id).await.state,
            crate::engine::JobState::Done
        );
    }
    assert_eq!(fake.calls(), 3);
}

#[tokio::test]
async fn retry_honors_retry_after_then_succeeds() {
    let fake = Fake::new(vec![b2(429, "too_many_requests", Some(1))]);
    let engine = EngineHandle::start(
        fake.clone(),
        test_budgets(2, 1),
        RetryPolicy::default(),
        256,
    );

    let (snapshots, mut rx) = engine.subscribe();
    assert!(snapshots.is_empty(), "attach before any job");

    // Two gate permits: the op runs once, fails 429, replays once.
    fake.release(2);
    let started = Instant::now();
    let id = engine.enqueue(upload_spec(1, "retry-file", b"payload"));

    let snap = engine.settled(id).await;
    let elapsed = started.elapsed();
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(snap.attempts, 2, "one failure + one replay");
    assert!(
        elapsed >= Duration::from_secs(1),
        "Retry-After 1s must be honored in the delay (elapsed {elapsed:?})"
    );

    let events = drain(&mut rx);
    let retries = count_retry_scheduled(&events);
    assert_eq!(retries, vec![(1, 1000)], "scheduled once, delay 1000ms");
    assert!(events.iter().any(|e| matches!(
        &**e,
        TransferEvent::StateChanged {
            from: crate::engine::JobState::Queued,
            to: crate::engine::JobState::Running,
            ..
        }
    )));
    assert!(
        events
            .iter()
            .any(|e| matches!(&**e, TransferEvent::Completed { .. }))
    );
}

#[tokio::test]
async fn fatal_400_fails_loud_after_single_attempt() {
    let fake = Fake::new(vec![b2(400, "bad_request", None)]);
    let engine = EngineHandle::start(
        fake.clone(),
        test_budgets(2, 1),
        RetryPolicy::default(),
        256,
    );

    let (_, mut rx) = engine.subscribe();
    fake.release(1); // one attempt only — a 400 must not be retried
    let id = engine.enqueue(upload_spec(1, "fatal", b"payload"));
    let snap = engine.settled(id).await;

    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert_eq!(snap.attempts, 1, "400 must never be retried");
    let events = drain(&mut rx);
    assert!(
        count_retry_scheduled(&events).is_empty(),
        "no retry may be scheduled for a 400"
    );
    assert!(events.iter().any(|e| matches!(
        &**e,
        TransferEvent::Failed { error, .. } if error.contains("status 400")
    )));
}

#[tokio::test]
async fn retry_exhaustion_fails_after_max_attempts() {
    let fake = Fake::new(vec![
        ConnectionError::Transport {
            message: "boom".into(),
        },
        ConnectionError::Transport {
            message: "boom".into(),
        },
        ConnectionError::Transport {
            message: "boom".into(),
        },
        ConnectionError::Transport {
            message: "boom".into(),
        }, // all 4 attempts fail
    ]);
    let policy = RetryPolicy {
        base_delay: Duration::from_millis(10),
        ..RetryPolicy::default()
    };
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), policy, 256);

    let (_, mut rx) = engine.subscribe();
    fake.release(4); // four attempts: 1 original + 3 replays
    let id = engine.enqueue(upload_spec(1, "exhausted", b"payload"));
    let snap = engine.settled(id).await;

    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert_eq!(snap.attempts, 4, "1 original + 3 replays at max_attempts 4");
    let events = drain(&mut rx);
    let mut retries = count_retry_scheduled(&events);
    retries.sort_by_key(|(attempt, _)| *attempt);
    assert_eq!(
        retries.iter().map(|(_, delay)| *delay).collect::<Vec<_>>(),
        vec![10, 20, 40],
        "exponential backoff 10/20/40ms"
    );
    assert_eq!(fake.calls(), 4);
}

#[tokio::test]
async fn cancel_before_start_runs_zero_ops() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);

    let id = engine.enqueue(upload_spec(1, "never", b"data"));
    assert!(engine.cancel(id), "cancel on a queued job is legal");

    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Cancelled));
    assert_eq!(fake.calls(), 0, "no executor call may happen");
}

#[tokio::test]
async fn cancel_while_op_running_settles_cancelled_after_checkpoint() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);

    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(upload_spec(1, "running", b"data"));
    assert!(fake.wait_running(1, Duration::from_secs(3)).await);
    assert!(engine.cancel(id), "cancel during an op is accepted");

    // Checkpoint law: the engine does not interrupt the op — release it.
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Cancelled));

    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(
        &**e,
        TransferEvent::StateChanged {
            from: crate::engine::JobState::Running,
            to: crate::engine::JobState::Cancelling,
            ..
        }
    )));
    assert!(events.iter().any(|e| matches!(
        &**e,
        TransferEvent::Completed {
            outcome: crate::engine::JobOutcome::Cancelled,
            ..
        }
    )));
}

#[tokio::test]
async fn pause_while_op_running_then_resume_completes() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);

    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(upload_spec(1, "pausable", b"data"));
    assert!(fake.wait_running(1, Duration::from_secs(3)).await);
    assert!(engine.pause(id), "pause during an op is accepted");

    // Checkpoint settles Paused once the in-flight op finishes. Two slots:
    // the in-flight op and the resume re-run (each gets its own turnstile
    // index — no recycling).
    fake.release(2);
    wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;

    assert!(engine.resume(id), "resume a paused job");
    fake.release(1); // re-run op owns its own turnstile index (non-recycling)
    // The turnstile does not recycle: the re-run op owns its own index and
    // needs its own released slot — prove progress by started-count.
    assert!(
        fake.wait_started(2, Duration::from_secs(3)).await,
        "resume re-runs the op"
    );
    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(snap.attempts, 2, "resume re-issues the op (documented law)");

    let events = drain(&mut rx);
    let transitions: Vec<_> = events
        .iter()
        .filter_map(|e| match &**e {
            TransferEvent::StateChanged { from, to, .. } => Some((*from, *to)),
            _ => None,
        })
        .collect();
    assert_eq!(
        transitions,
        vec![
            (
                crate::engine::JobState::Queued,
                crate::engine::JobState::Running
            ),
            (
                crate::engine::JobState::Running,
                crate::engine::JobState::Pausing
            ),
            (
                crate::engine::JobState::Pausing,
                crate::engine::JobState::Paused
            ),
            (
                crate::engine::JobState::Paused,
                crate::engine::JobState::Queued
            ),
            (
                crate::engine::JobState::Queued,
                crate::engine::JobState::Running
            ),
            (
                crate::engine::JobState::Running,
                crate::engine::JobState::Done
            ),
        ]
    );
}

#[tokio::test]
async fn pause_before_start_never_runs_an_op() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);

    let id = engine.enqueue(upload_spec(1, "queued-pause", b"data"));
    assert!(engine.pause(id));

    wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(fake.calls(), 0);

    // Resume completes it (single op, gate released first).
    fake.release(1);
    assert!(engine.resume(id));
    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(fake.calls(), 1);
}

#[tokio::test]
async fn integrity_mismatch_fails_loud() {
    // Download with a listing sha1 that disagrees with the received bytes.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    // Pre-load a permit so the op runs immediately and completes.
    fake.release(1);

    let spec = download_spec(1, "corrupted", sha1_hex(b"different-bytes"));
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    let outcome = snap.outcome.expect("failed outcome");
    match &outcome {
        crate::engine::JobOutcome::Failed(error) => {
            assert!(error.contains("integrity"), "error: {error}");
            assert!(error.contains("sha1"), "error: {error}");
        }
        other => panic!("expected Failed outcome, got {other:?}"),
    }
    assert_eq!(fake.calls(), 1, "integrity failure never retries");
}

#[tokio::test]
async fn integrity_upload_mismatch_fails_loud() {
    // Spec claims a wrong digest → receipt (correct) disagrees → loud fail.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(1);

    let spec = JobSpec::Upload {
        connection_id: 1,
        bucket_id: "bucket".into(),
        file_name: "wrong-digest".into(),
        content_type: "text/plain".into(),
        source: PayloadSource::Memory(Arc::new(b"bytes".to_vec())),
        expected_sha1: Some("d3adbeefd3adbeefd3adbeefd3adbeefd3adbeef".into()),
    };
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(matches!(
        snap.outcome,
        Some(crate::engine::JobOutcome::Failed(ref e)) if e.contains("receipt sha1")
    ));
}

#[tokio::test]
async fn requeue_failed_job_runs_fresh() {
    let fake = Fake::new(vec![b2(400, "bad_request", None)]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(2);

    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(upload_spec(1, "requeue-me", b"payload"));
    let failed = engine.settled(id).await;
    assert_eq!(failed.state, crate::engine::JobState::Failed);

    assert!(engine.requeue(id), "Failed → Queued is the legal requeue");
    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(snap.attempts, 2, "fresh run counted separately");

    let events = drain(&mut rx);
    assert!(events.iter().any(|e| matches!(
        &**e,
        TransferEvent::StateChanged {
            from: crate::engine::JobState::Failed,
            to: crate::engine::JobState::Queued,
            ..
        }
    )));
}

// --------------------------------------------- T017 slice 3 (perm delete)
//
// DeleteVersions engine laws: one wire delete per frozen target in plan
// order; honest not_found tolerance (a version that vanished since the
// walk is absorbed, never re-issued); kill-resume at the FIRST non-
// absorbed target (irreversibility law — no restart-from-scratch); cancel
// settles with exactly the work that was done.

fn perm_delete_spec(targets: &[(&str, &str, u64)]) -> JobSpec {
    JobSpec::DeleteVersions {
        connection_id: 1,
        bucket_id: "bucket-test".into(),
        key: "docs/report.txt".into(),
        targets: targets
            .iter()
            .map(|(id, name, bytes)| DeleteTarget {
                file_id: (*id).into(),
                file_name: (*name).into(),
                bytes: *bytes,
            })
            .collect::<Vec<_>>()
            .into(),
    }
}

fn perm_delete_plan() -> Vec<(&'static str, &'static str, u64)> {
    // Wire order: versions first, hide marker LAST (the walk law).
    vec![
        ("4_v1", "docs/report.txt", 150),
        ("4_v2", "docs/report.txt", 150),
        ("4_m_marker", "docs/report.txt", 0),
    ]
}

#[tokio::test]
async fn perm_delete_deletes_every_version_in_plan_order() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(perm_delete_spec(&perm_delete_plan()));

    assert!(fake.wait_started(1, Duration::from_secs(3)).await);
    fake.release(3);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));

    // Every row the walk saw dies — regular versions AND the marker —
    // in wire order (receipts absorb one-at-a-time; a reordered flow
    // would violate the crash-window law).
    assert_eq!(
        fake.copied_source_ids(),
        perm_delete_plan()
            .iter()
            .map(|(id, name, _)| ((*id).to_string(), (*name).to_string()))
            .collect::<Vec<_>>(),
        "all versions deleted, exact plan order"
    );

    // Byte honesty: the frozen plan sum is the job budget, and one marker
    // row carries 0 bytes (nothing to count for a name entry).
    let expected: u64 = perm_delete_plan().iter().map(|(_, _, b)| b).sum();
    assert_eq!(snap.bytes_done, expected);
    assert_eq!(snap.bytes_total, expected);
    assert_eq!(snap.kind, crate::engine::JobKind::PermDelete);
}

#[tokio::test]
async fn perm_delete_not_found_crash_window_is_absorbed_and_continues() {
    // Law: between the enqueue walk and the delete call, the version may
    // have vanished (B2 GC, race). The exact `not_found` code for the
    // STAGED target is absorbed honestly — no retry storm, no fake re-
    // delete — and the job moves to the next target.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(perm_delete_spec(&perm_delete_plan()));

    assert!(fake.wait_started(1, Duration::from_secs(3)).await);
    fake.stage_failure(b2(400, "not_found", None));
    fake.release(1);
    assert!(fake.wait_started(2, Duration::from_secs(3)).await);
    fake.release(2);
    let snap = engine.settled(id).await;

    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    // The fake records EVERY receipt it builds, even one a plan error will
    // reject (side effects fire before the popped plan is applied) — so the
    // failed v1 delete is present too. The tolerance proof: with the
    // failure absorbed, t1 AND the marker still ran and the job COMPLETED
    // (a non-tolerant engine would have died at t0: no_retry, trace [v1]).
    assert_eq!(
        fake.copied_source_ids(),
        perm_delete_plan()
            .iter()
            .map(|(id, name, _)| ((*id).to_string(), (*name).to_string()))
            .collect::<Vec<_>>(),
        "exact plan order, no re-issue of the absorbed target"
    );
    assert_eq!(fake.calls(), 3, "one call per plan row, zero re-issues");
}

#[tokio::test]
async fn perm_delete_kill_resumes_at_first_non_absorbed_target() {
    // Irreversibility law: deletes already absorbed stay absorbed — the
    // resumed shell replays ONLY the tail (never re-deletes a version,
    // never re-walks to find leftovers). Bytes: the receipt shell carries
    // the absorbed work.
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let sink = Arc::new(MemoryCheckpoints::new());

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(perm_delete_spec(&perm_delete_plan()));

    // Absorb exactly the first target, park the second, kill.
    assert!(fake.wait_started(1, Duration::from_secs(3)).await);
    fake.release(1);
    assert!(fake.wait_started(2, Duration::from_secs(3)).await);
    drop(engine); // kill mid-delete (t1 parked at the gate)

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        outcomes[0].action,
        RecoveryAction::ResumedAsPaused
    ));
    assert_eq!(
        engine2.snapshot(id).unwrap().bytes_done,
        0,
        "claim-time byte reset — the rerun re-accumulates from its own absorbs"
    );
    assert!(engine2.resume(id), "recovered delete job resumes");
    fake2.release(2); // t1 tail + marker tail
    let snap = engine2.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));

    // The NEW executor only ever saw the tail — v1's delete lives in the
    // absorb shell, NOT in a replayed call. On Done the engine normalizes
    // bytes_done to the plan total (absolute law: every planned byte of
    // the key really is gone — the shell's v1 counts too).
    let tail: Vec<String> = fake2
        .copied_source_ids()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(tail, vec!["4_v2".to_string(), "4_m_marker".to_string()]);
    assert_eq!(snap.bytes_done, 300);
    assert_eq!(snap.bytes_total, 300);
}

#[tokio::test]
async fn perm_delete_cancel_mid_delete_absorbs_then_settles_cancelled() {
    // Checkpoint law: the engine does not interrupt the op — cancel parks
    // the job, release(1) lets the in-flight v1 delete return, its receipt
    // absorbs HONESTLY (that version really died), and the loop head gate
    // refuses the remaining tail. Exactly one version less than the plan.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(perm_delete_spec(&perm_delete_plan()));

    assert!(fake.wait_started(1, Duration::from_secs(3)).await);
    assert!(engine.cancel(id), "delete cancel accepted");
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Cancelled));
    assert_eq!(
        fake.copied_source_ids(),
        vec![("4_v1".to_string(), "docs/report.txt".to_string())],
        "only the in-flight delete really ran"
    );
    assert_eq!(snap.bytes_done, 150);
    assert_eq!(fake.calls(), 1, "the tail never staged");
}

// ------------------------------------------------- claim-time byte reset
//
// Re-entry law: a small job that re-enters the queue (resume or requeue)
// carries `bytes_done == total` from its absorbed run into the re-run —
// which is what made the UI read "full of full" while the job was still
// working. The claim clears small-job bytes and publishes a fresh zero
// Progress so attached surfaces restart at 0%. Multipart claims are
// exempt: absorbed part bytes are the resume hook (T011).

#[tokio::test]
async fn resumed_small_job_claim_resets_bytes_for_the_rerun() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    let (_, mut rx) = engine.subscribe();

    let payload = b"stale-check";
    let id = engine.enqueue(upload_spec(1, "fresh", payload));
    wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    assert!(engine.pause(id), "pause accepted at the next boundary");

    fake.release(2);
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(
        snap.bytes_done,
        payload.len() as u64,
        "pause-after-absorb carries the full total — the stale carrier this resets"
    );

    assert!(engine.resume(id), "resume a paused job");
    fake.release(1);
    assert!(
        fake.wait_started(2, Duration::from_secs(3)).await,
        "resume re-runs the op"
    );

    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(snap.attempts, 2, "resume re-issues the op (documented law)");
    assert_eq!(
        snap.bytes_done,
        payload.len() as u64,
        "completion re-absorbs the total"
    );

    let events = drain(&mut rx);
    let zero_publishes = events
        .iter()
        .filter(|e| matches!(&***e, TransferEvent::Progress { bytes_done: 0, .. }))
        .count();
    assert_eq!(
        zero_publishes, 2,
        "claim publishes a fresh zero Progress per small-job run (enqueue claim + resume claim)"
    );
}

#[tokio::test]
async fn requeued_download_claim_resets_bytes_for_the_rerun() {
    let dir = tmp_dir("dl-recycle");
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    let (_, mut rx) = engine.subscribe();
    fake.release(2);

    let id = engine.enqueue(JobSpec::Download {
        connection_id: 1,
        bucket_id: "bucket-test".into(),
        file_id: "4_dl_recycle".into(),
        file_name: "dl-recycle.bin".into(),
        expected_sha1: sha1_hex(DOWNLOAD_BODY),
        destination: Some(dir.clone()), // a directory → persist always fails loud
    });
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(
        matches!(snap.outcome, Some(crate::engine::JobOutcome::Failed(ref e)) if e.contains("persisting download")),
        "the destination really is the failure"
    );
    assert_eq!(
        snap.bytes_done,
        DOWNLOAD_BODY.len() as u64,
        "the wire succeeded and absorbed before the persist failed — the stale carrier"
    );

    assert!(engine.requeue(id), "Failed → Queued is the legal requeue");
    assert!(
        fake.wait_started(2, Duration::from_secs(3)).await,
        "requeue re-runs the op"
    );
    let snap = engine.settled(id).await;
    assert_eq!(
        snap.state,
        crate::engine::JobState::Failed,
        "the destination is still unusable"
    );
    assert_eq!(snap.attempts, 2, "fresh run counted separately");

    let events = drain(&mut rx);
    let zero_publishes = events
        .iter()
        .filter(|e| matches!(&***e, TransferEvent::Progress { bytes_done: 0, .. }))
        .count();
    assert_eq!(
        zero_publishes, 2,
        "claim publishes a fresh zero Progress per small-job run (enqueue claim + requeue claim)"
    );
    std::fs::remove_dir_all(&dir).expect("tmp cleaned");
}

#[tokio::test]
async fn claimed_multipart_job_keeps_absorbed_bytes_across_resume() {
    // Scoping canary for the claim-time reset: a large job's absorbed part
    // bytes are the resume hook (T011) — the cumulative counter must survive
    // the claim untouched so the resumed job continues at the NEXT part and
    // per-part progress reads the cumulative total.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);
    let (_, mut rx) = engine.subscribe();

    let payload = vec![0x42u8; 1_000_000];
    let spec = upload_large_spec(
        1,
        "cumulative.bin",
        &payload,
        500_000,
        Some(sha1_hex(&payload)),
    );
    let id = engine.enqueue(spec);
    wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    fake.release(1);
    tokio::task::yield_now().await;
    assert!(engine.pause(id), "pause accepted while running");
    fake.release(3);
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(
        snap.bytes_done, 500_000,
        "paused exactly after part 1 was absorbed"
    );

    assert!(engine.resume(id), "resume from Paused");
    fake.release(2);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(
        snap.bytes_done, 1_000_000,
        "absorbed part bytes survived the claim; part 2 stacked on top"
    );

    let events = drain(&mut rx);
    let values: Vec<u64> = events
        .iter()
        .filter_map(|e| match &**e {
            TransferEvent::Progress { bytes_done, .. } => Some(*bytes_done),
            _ => None,
        })
        .collect();
    // Scoping canary, updated for part-local streaming: the enqueue reveal
    // (exact total attached) is the ONLY zero publish and precedes
    // everything; folds and absorbs then stack strictly upward. A claim
    // itself never publishes zero.
    assert_eq!(
        values,
        vec![0, 250_000, 500_000, 750_000, 1_000_000, 1_000_000],
        "ledger: enqueue reveal then part-local folds and absorbs, monotone; the
             duplicate closing value is the settle-completed publish"
    );
}

#[tokio::test]
async fn large_file_progress_staircase_is_part_local() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(4, 4), no_retry(), 256);
    let payload = vec![0x42u8; 1_000_000]; // two 500_000-byte parts
    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(upload_large_spec(
        1,
        "stairs.bin",
        &payload,
        500_000,
        Some(sha1_hex(&payload)),
    ));

    fake.release(8); // start + part 1 + part 2 + finish, one continuous run
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.bytes_done, 1_000_000);

    let events = drain(&mut rx);
    let values: Vec<u64> = events
        .iter()
        .filter_map(|e| match &**e {
            TransferEvent::Progress { bytes_done, .. } => Some(*bytes_done),
            _ => None,
        })
        .collect();
    assert_eq!(
        values,
        vec![0, 250_000, 500_000, 750_000, 1_000_000, 1_000_000],
        "staircase ledger: reveal, part-1 fold, part-1 absorb, part-2 fold, part-2
             absorb, settle-completed publish"
    );

    let reports = fake.shared.reports.lock().expect("fake: reports").clone();
    assert_eq!(
        reports,
        vec![
            (250_000u64, "part:1:500000".to_string()),
            (250_000u64, "part:2:500000".to_string())
        ],
        "one fold per part — the fold value is PART-LOCAL (half the part), in part order"
    );
}

#[tokio::test]
async fn intra_part_folds_are_display_only_across_retries() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(4, 4), no_retry(), 256);
    let payload = vec![0x42u8; 1_000_000]; // two 500_000-byte parts
    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(upload_large_spec(
        1,
        "fold_retry.bin",
        &payload,
        500_000,
        Some(sha1_hex(&payload)),
    ));

    // Let the start op through; part 1 parks on the turnstile.
    fake.release(1);
    tokio::task::yield_now().await;
    // Inject the part-1 failure while it is parked, then let it through: the
    // fold fires, the op fails on the injected error.
    fake.shared
        .plans
        .lock()
        .expect("fake: plans")
        .push(b2(400, "bad_request", None));
    fake.release(8);

    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Failed,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(
        snap.bytes_done, 0,
        "a failed attempt's fold is display-only; the ledger stays 0"
    );

    // Requeue replays the unstarted part against the same started file.
    assert!(engine.requeue(id));
    fake.release(8);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(
        snap.bytes_done, 1_000_000,
        "retried part absorbs on the clean base; no fold pollution"
    );

    let reports = fake.shared.reports.lock().expect("fake: reports").clone();
    assert_eq!(
        reports,
        vec![
            (250_000u64, "part:1:500000".to_string()),
            (250_000u64, "part:1:500000".to_string()),
            (250_000u64, "part:2:500000".to_string())
        ],
        "a fold per part attempt from base 0 — the failed fold never wrote the ledger"
    );

    let events = drain(&mut rx);
    let values: Vec<u64> = events
        .iter()
        .filter_map(|e| match &**e {
            TransferEvent::Progress { bytes_done, .. } => Some(*bytes_done),
            _ => None,
        })
        .collect();
    assert!(
        values.iter().all(|&v| v <= 1_000_000),
        "ledger never exceeds the payload total: {values:?}"
    );
}

#[tokio::test]
async fn large_file_enqueue_reveals_exact_total_before_claim() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 2), no_retry(), 64);
    let payload = vec![0x42u8; 900_000];

    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(upload_large_spec(
        1,
        "reveal.bin",
        &payload,
        500_000,
        Some(sha1_hex(&payload)),
    ));

    // No release: the pump has not run an op — the first two events are the
    // enqueue pair, and the reveal carries the plan's EXACT total.
    let queued = rx.recv().await.expect("first event");
    assert!(matches!(
        &*queued,
        TransferEvent::Queued { job_id, .. } if *job_id == id
    ));
    let reveal = rx.recv().await.expect("second event");
    assert!(matches!(
        &*reveal,
        TransferEvent::Progress {
            job_id: job,
            bytes_done: 0,
            bytes_total: 900_000,
        } if *job == id
    ));
}

#[tokio::test]
async fn attach_sees_snapshot_then_tail() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(1);

    let first = engine.enqueue(upload_spec(1, "settled-early", b"data"));
    let snap = engine.settled(first).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    let (snapshots, mut rx) = engine.subscribe();
    assert_eq!(snapshots.len(), 1, "snapshot-on-attach has the first job");
    assert_eq!(snapshots[0].state, crate::engine::JobState::Done);

    // Tail: enqueue another job — the attached subscriber sees it live.
    fake.release(1);
    let second = engine.enqueue(upload_spec(1, "tail-visible", b"data"));
    let mut saw_queued = false;
    let deadline = Instant::now() + Duration::from_secs(3);
    while !saw_queued && Instant::now() < deadline {
        for ev in drain(&mut rx) {
            if matches!(&*ev, TransferEvent::Queued { job_id, .. } if *job_id == second) {
                saw_queued = true;
            }
        }
        if !saw_queued {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    assert!(saw_queued, "tail events must reach late attachers");
    assert_eq!(
        engine.settled(second).await.state,
        crate::engine::JobState::Done
    );
    let (snapshots, _) = engine.subscribe();
    assert_eq!(snapshots.len(), 2);
}

#[tokio::test]
async fn control_apis_reject_illegal_requests() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(1);

    let id = engine.enqueue(upload_spec(1, "control", b"data"));
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    // Done is terminal: zero control requests change it.
    assert!(!engine.pause(id), "pause on Done");
    assert!(!engine.cancel(id), "cancel on Done");
    assert!(!engine.requeue(id), "requeue on Done");
    assert!(!engine.resume(id), "resume on non-Paused");
}

// --------------------------------------------------------------------------
// Disk payload laws (slice 2): the engine does the disk IO — b2-client never
// touches the filesystem. Prep/write failures are non-retryable.
// --------------------------------------------------------------------------

fn tmp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("t010-{}-{}", tag, std::process::id()));
    std::fs::create_dir_all(&dir).expect("tmp dir created");
    dir
}

#[tokio::test]
async fn upload_from_disk_source_sends_the_files_bytes() {
    let dir = tmp_dir("up-src");
    let path = dir.join("source.bin");
    let content = b"disk-source-bytes-0123456789";
    std::fs::write(&path, content).expect("source file written");

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(1);

    let spec = JobSpec::Upload {
        connection_id: 1,
        bucket_id: "bucket".into(),
        file_name: "from-disk.bin".into(),
        content_type: "application/octet-stream".into(),
        source: PayloadSource::File(path.to_path_buf()),
        expected_sha1: Some(sha1_hex(content)),
    };
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    let captured = fake.shared.payloads.lock().expect("fake: payloads");
    assert_eq!(captured.len(), 1, "exactly one op ran");
    assert_eq!(
        captured.first().expect("one payload").as_ref(),
        content,
        "the executor received the file's bytes verbatim"
    );

    std::fs::remove_dir_all(&dir).expect("tmp cleaned");
}

#[tokio::test]
async fn download_persists_verified_body_to_destination() {
    let dir = tmp_dir("dl-dst");
    let destination = dir.join("landed.bin");

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(1); // open the gate: exactly one op, exactly once

    let spec = JobSpec::Download {
        connection_id: 1,
        bucket_id: "bucket-test".into(),
        file_id: "4_dl_dst".into(),
        file_name: "dl-dst.bin".into(),
        expected_sha1: sha1_hex(DOWNLOAD_BODY).to_string(),
        destination: Some(destination.clone()),
    };
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    let landed = std::fs::read(&destination).expect("destination written");
    assert_eq!(
        landed.as_slice(),
        DOWNLOAD_BODY,
        "the verified body exactly lands on disk"
    );

    std::fs::remove_dir_all(&dir).expect("tmp cleaned");
}

#[tokio::test]
async fn upload_missing_disk_source_fails_loud_never_retried() {
    let mut rx;
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    let (_, rx_) = engine.subscribe();
    rx = rx_;

    let spec = JobSpec::Upload {
        connection_id: 1,
        bucket_id: "bucket".into(),
        file_name: "ghost.bin".into(),
        content_type: "application/octet-stream".into(),
        source: PayloadSource::File("/nonexistent/t010-ghost.bin".into()),
        expected_sha1: None,
    };
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(
        matches!(
            snap.outcome,
            Some(crate::engine::JobOutcome::Failed(ref e)) if e.contains("reading upload source")
        ),
        "names the unreadable source: {:?}",
        snap.outcome
    );
    assert_eq!(snap.attempts, 0, "prep failure never reached the executor");
    assert_eq!(fake.shared.calls.load(Ordering::SeqCst), 0);

    // Non-retryable: no RetryScheduled event exists for this job.
    let events = drain(&mut rx);
    assert!(
        !events.iter().any(|e| matches!(
            &**e,
            TransferEvent::RetryScheduled { job_id, .. } if *job_id == id
        )),
        "a missing file never fixes itself — no retry scheduled"
    );
    drop(rx);
}

#[tokio::test]
async fn download_disk_write_failure_fails_loud_never_retried() {
    // Destination is a DIRECTORY — the write fails deterministically (EISDIR).
    let dir = tmp_dir("dl-bad-dst");

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 1), no_retry(), 256);
    fake.release(1);

    let spec = JobSpec::Download {
        connection_id: 1,
        bucket_id: "bucket-test".into(),
        file_id: "4_dl_bad".into(),
        file_name: "dl-bad.bin".into(),
        expected_sha1: sha1_hex(DOWNLOAD_BODY).to_string(),
        destination: Some(dir.clone()),
    };
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(
        matches!(
            snap.outcome,
            Some(crate::engine::JobOutcome::Failed(ref e)) if e.contains("persisting download")
        ),
        "names the failing destination: {:?}",
        snap.outcome
    );
    assert_eq!(snap.attempts, 1, "the op DID run — wire succeeded");

    std::fs::remove_dir_all(&dir).expect("tmp cleaned");
}

// --------------------------------------------------------- multipart flow

/// Minimal test-side planner (engine-agnostic — mirrors what the caller
/// builds from b2_client::plan_large_parts; D1 keeps b2-client out of the
/// engine, so the tests keep it out of the specs too).
fn part_plan(payload: &[u8], max_part: u64) -> std::sync::Arc<[PartSlice]> {
    let total = payload.len() as u64;
    let mut slices = Vec::new();
    let mut offset = 0u64;
    let mut number = 1u32;
    while offset < total {
        let len = (total - offset).min(max_part);
        slices.push(PartSlice {
            number,
            offset,
            len,
        });
        offset += len;
        number += 1;
    }
    slices.into()
}

fn upload_large_spec(
    connection: u64,
    name: &str,
    payload: &[u8],
    max_part: u64,
    expected_sha1: Option<String>,
) -> JobSpec {
    JobSpec::UploadLarge {
        connection_id: connection,
        bucket_id: "bucket".into(),
        file_name: name.into(),
        content_type: "application/octet-stream".into(),
        source: PayloadSource::Memory(Arc::new(payload.to_vec())),
        plan: part_plan(payload, max_part),
        expected_sha1,
    }
}

fn upload_large_spec_file(
    connection: u64,
    name: &str,
    path: &std::path::Path,
    total: u64,
    max_part: u64,
    expected_sha1: String,
) -> JobSpec {
    let plan: Vec<PartSlice> = {
        let mut slices = Vec::new();
        let mut offset = 0u64;
        let mut number = 1u32;
        while offset < total {
            let len = (total - offset).min(max_part);
            slices.push(PartSlice {
                number,
                offset,
                len,
            });
            offset += len;
            number += 1;
        }
        slices
    };
    JobSpec::UploadLarge {
        connection_id: connection,
        bucket_id: "bucket".into(),
        file_name: name.into(),
        content_type: "application/octet-stream".into(),
        source: PayloadSource::File(path.to_path_buf()),
        plan: plan.into(),
        expected_sha1: Some(expected_sha1),
    }
}

#[tokio::test]
async fn large_file_upload_drives_start_parts_finish_in_order() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let payload = vec![7u8; 1_000_000];
    let part1 = sha1_hex(&payload[..500_000]);
    let part2 = sha1_hex(&payload[500_000..]);
    let spec = upload_large_spec(1, "big.bin", &payload, 500_000, Some(sha1_hex(&payload)));

    let (_, mut rx) = engine.subscribe();
    fake.release(4); // start + 2 parts + finish, one permit each
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;

    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(
        fake.started_tags(),
        vec![
            "start:big.bin".to_string(),
            "part:1:500000".to_string(),
            "part:2:500000".to_string(),
            "finish:4_zfake1:2".to_string(),
        ],
        "strict op stream: start → parts in plan order → finish"
    );
    assert_eq!(
        fake.finish_arrays(),
        vec![vec![part1, part2]],
        "finish carries the server-acknowledged digests in plan order"
    );
    assert_eq!(snap.bytes_done, 1_000_000);
    assert_eq!(snap.bytes_total, 1_000_000);
    assert_eq!(snap.attempts, 4, "one attempt per op");

    let events = drain(&mut rx);
    assert!(
        count_retry_scheduled(&events).is_empty(),
        "the happy path never schedules a retry"
    );
    let progresses: Vec<(u64, u64)> = events
        .iter()
        .filter_map(|e| match &**e {
            TransferEvent::Progress {
                bytes_done,
                bytes_total,
                ..
            } => Some((*bytes_done, *bytes_total)),
            _ => None,
        })
        .collect();
    assert!(
        progresses.contains(&(1_000_000, 1_000_000)),
        "final progress reaches the plan total: {progresses:?}"
    );
}

#[tokio::test]
async fn large_file_part_failure_retries_the_same_part() {
    let fake = Fake::new(vec![]);
    let policy = RetryPolicy {
        base_delay: Duration::from_millis(5),
        max_attempts: 3,
        ..RetryPolicy::default()
    };
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), policy, 256);

    let payload = vec![9u8; 800_000];
    let spec = upload_large_spec(1, "retry.bin", &payload, 400_000, Some(sha1_hex(&payload)));

    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(spec);
    // determinism (current-thread): the engine parks inside start's gate;
    // stage a failure to be consumed by the NEXT popped op (part 1).
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(snap.state, crate::engine::JobState::Running);
    fake.release(1); // start runs and absorbs; engine parks in part-1's gate
    tokio::task::yield_now().await;
    // consumed by the parked part-1 on release
    fake.stage_failure(b2(500, "internal_error", None));
    fake.release(4); // part1 fails → part1 replay → part2 → finish

    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(
        fake.started_tags(),
        vec![
            "start:retry.bin".to_string(),
            "part:1:400000".to_string(),
            "part:1:400000".to_string(),
            "part:2:400000".to_string(),
            "finish:4_zfake1:2".to_string(),
        ],
        "the failed part retries AS THE SAME PART; later parts unaffected"
    );
    assert_eq!(
        snap.attempts, 5,
        "start(1) + part1(2) + replay(3) + part2(4) + finish(5)"
    );
    assert_eq!(
        fake.finish_arrays(),
        vec![vec![
            sha1_hex(&payload[..400_000]),
            sha1_hex(&payload[400_000..])
        ]],
        "the acked digest comes from the retry that succeeded"
    );
    assert_eq!(count_retry_scheduled(&drain(&mut rx)).len(), 1);
}

#[tokio::test]
async fn large_file_pause_between_parts_resumes_at_the_next_part() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let payload = vec![0x42u8; 1_000_000];
    let spec = upload_large_spec(
        1,
        "resumable.bin",
        &payload,
        500_000,
        Some(sha1_hex(&payload)),
    );

    let id = engine.enqueue(spec);
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(snap.state, crate::engine::JobState::Running);
    // start absorbs; the engine parks inside part-1's gate
    fake.release(1);
    tokio::task::yield_now().await;
    assert!(engine.pause(id), "pause accepted while running");
    // part-1 executes on release, is absorbed, and the post-Ok checkpoint
    // settles Paused — part-2 is never staged.
    fake.release(3);
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(
        snap.bytes_done, 500_000,
        "paused exactly after part 1 was absorbed"
    );
    assert_eq!(
        fake.started_tags(),
        vec![
            "start:resumable.bin".to_string(),
            "part:1:500000".to_string(),
        ],
        "paused flow: no part beyond the absorbed one was staged"
    );
    assert!(engine.resume(id), "resume from Paused");

    // Resume re-stages load_op: continues at the FIRST UNABSORBED part.
    fake.release(2);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(snap.bytes_done, 1_000_000);

    let tags = fake.started_tags();
    assert_eq!(
        tags,
        vec![
            "start:resumable.bin".to_string(),
            "part:1:500000".to_string(),
            "part:2:500000".to_string(),
            "finish:4_zfake1:2".to_string(),
        ],
        "the resumed job continues at the next part — NO absorbed part re-rolled"
    );
    assert_eq!(
        fake.finish_arrays(),
        vec![vec![
            sha1_hex(&payload[..500_000]),
            sha1_hex(&payload[500_000..])
        ]],
        "assembled from the part digests, not re-reads"
    );
}

#[tokio::test]
async fn large_file_cancel_mid_flow_cleans_up_server_side() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let payload = vec![1u8; 800_000];
    let spec = upload_large_spec(
        1,
        "cancelme.bin",
        &payload,
        400_000,
        Some(sha1_hex(&payload)),
    );

    let id = engine.enqueue(spec);
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(snap.state, crate::engine::JobState::Running);
    // start absorbs; the engine parks inside part-1's gate
    fake.release(1);
    tokio::task::yield_now().await;
    assert!(engine.cancel(id), "cancel accepted while running");
    // part-1 executes and is absorbed; the post-Ok checkpoint settles
    // Cancelled, and the cleanup issues the server-side cancel.
    fake.release(3);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Cancelled));

    let tags = fake.started_tags();
    let cancel_tags: Vec<&String> = tags.iter().filter(|t| t.starts_with("cancel:")).collect();
    assert_eq!(
        cancel_tags.len(),
        1,
        "exactly one server-side cancel of the unfinished file: {tags:?}"
    );
    assert!(
        cancel_tags[0].starts_with("cancel:4_zfake"),
        "cancel targets the minted unfinished file id: {tags:?}"
    );
    assert!(
        !tags.iter().any(|t| t.starts_with("finish:")),
        "a cancelled multipart upload never finishes: {tags:?}"
    );
}

#[tokio::test]
async fn large_file_cancel_wins_over_part_failure() {
    // cancel-vs-fail race: the cancel request lands while a part is parked;
    // the part then FAILS (staged plan) — Cancelling → Failed is illegal,
    // so the cancel path owns the settle and the job ends Cancelled.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let payload = vec![2u8; 800_000];
    let spec = upload_large_spec(1, "race.bin", &payload, 400_000, Some(sha1_hex(&payload)));

    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(spec);
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(snap.state, crate::engine::JobState::Running);
    // start absorbs; the engine parks inside part-1's gate
    fake.release(1);
    tokio::task::yield_now().await;
    assert!(engine.cancel(id));
    // consumed by the parked part-1 on release: the part FAILS while the
    // record is Cancelling.
    fake.stage_failure(b2(500, "internal_error", None));
    fake.release(3);

    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Cancelled));
    assert!(
        !drain(&mut rx)
            .iter()
            .any(|e| matches!(&**e, TransferEvent::Failed { .. })),
        "the cancelled job does not publish Failed (cancel won the race)"
    );
    let tags = fake.started_tags();
    assert_eq!(
        tags.iter().filter(|t| t.starts_with("cancel:")).count(),
        1,
        "server-side cancel still issued despite the failed part: {tags:?}"
    );
}

#[tokio::test]
async fn large_file_failures_never_orphan_the_half_built_server_file() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let payload = vec![3u8; 400_000];
    // expected digest disagrees with the real content → the finish-time
    // whole-file check fails loud AFTER parts are on B2.
    let spec = upload_large_spec(
        1,
        "orphan.bin",
        &payload,
        400_000,
        Some(sha1_hex(b"deliberately-wrong-content")),
    );

    let id = engine.enqueue(spec);
    fake.release(3); // start + part + finish attempt
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(snap.has_failed_with("assembled sha1"));

    let tags = fake.started_tags();
    assert_eq!(
        tags.iter().filter(|t| t.starts_with("cancel:")).count(),
        1,
        "the half-built unfinished file is cancelled best-effort on failure: {tags:?}"
    );
}

#[tokio::test]
async fn large_file_source_mutation_is_caught_at_finish() {
    // Mutation law: parts are read at attempt-time; a file rewritten between
    // part reads assembles a file that never existed. Per-part digests stay
    // green (each part matches ITS bytes) — the WHOLE-FILE re-read at finish
    // is what catches the drift against the spec's expected_sha1.
    let dir = tmp_dir("t010-slice3-mutation");
    let path = dir.join("mutating.bin");
    let original = vec![0xAAu8; 800_000];
    std::fs::write(&path, &original).expect("write source");

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let spec = upload_large_spec_file(
        1,
        "mutating.bin",
        &path,
        800_000,
        400_000,
        sha1_hex(&original),
    );

    let id = engine.enqueue(spec);
    let _ = wait_state(
        &engine,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(3),
    )
    .await;
    // Rewrite BEFORE the engine resumes (current-thread determinism): every
    // part read (and the whole-file re-read) sees the MUTATED bytes, while
    // expected_sha1 stays the original digest.
    let mutated = vec![0xBBu8; 800_000];
    assert_ne!(sha1_hex(&original), sha1_hex(&mutated));
    std::fs::write(&path, &mutated).expect("mutate source");
    fake.release(4); // start + 2 parts + finish

    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(
        snap.has_failed_with("assembled sha1"),
        "finish-time whole-file digest catches the drift: {:?}",
        snap.outcome
    );

    let tags = fake.started_tags();
    assert!(
        tags.iter().any(|t| t.starts_with("cancel:")),
        "failed-after-parts cleans up the server-side transfer: {tags:?}"
    );
    std::fs::remove_dir_all(&dir).expect("tmp cleaned");
}

#[tokio::test]
async fn large_file_missing_disk_source_fails_before_parts() {
    let dir = tmp_dir("t010-slice3-missing");
    let path = dir.join("ghost.bin"); // never written

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);

    let spec = upload_large_spec_file(
        1,
        "ghost.bin",
        &path,
        400_000,
        400_000,
        sha1_hex(b"irrelevant"),
    );

    let (_, mut rx) = engine.subscribe();
    fake.release(2); // start + the cleanup cancel of the minted file
    let id = engine.enqueue(spec);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(snap.has_failed_with("upload source"));

    assert_eq!(
        fake.calls(),
        2,
        "start + the failure-cleanup cancel; part prep failed before any part op"
    );
    assert!(
        count_retry_scheduled(&drain(&mut rx)).is_empty(),
        "prep failures are not retried"
    );
    let tags = fake.started_tags();
    assert_eq!(
        tags,
        vec!["start:ghost.bin".to_string(), "cancel:4_zfake1".to_string()],
        "the started unfinished file is cleaned up on the prep failure"
    );

    std::fs::remove_dir_all(&dir).expect("tmp cleaned");
}

// ------------------------------------------------------------------ history

#[derive(Default)]
struct CaptureSink {
    rows: Mutex<Vec<TransferSummary>>,
}

impl TransferHistory for CaptureSink {
    fn record(&self, summary: &TransferSummary) {
        self.rows
            .lock()
            .expect("capture: rows lock")
            .push(summary.clone());
    }
}

impl CaptureSink {
    fn rows(&self) -> Vec<TransferSummary> {
        self.rows.lock().expect("capture: rows lock").clone()
    }
}

#[tokio::test]
async fn completed_jobs_land_exactly_one_history_row() {
    let fake = Fake::new(vec![]);
    let sink = Arc::new(CaptureSink::default());
    let engine = EngineHandle::start_with_history(
        fake.clone(),
        test_budgets(2, 1),
        no_retry(),
        256,
        sink.clone(),
    );
    let id = engine.enqueue(upload_spec(1, "hist-ok.bin", b"historian"));
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    let rows = sink.rows();
    assert_eq!(rows.len(), 1, "exactly one settle → exactly one sink call");
    let row = &rows[0];
    assert_eq!(row.job_id, id);
    assert_eq!(row.kind, "upload");
    assert_eq!(row.bucket_id, "bucket");
    assert_eq!(row.remote_key, "hist-ok.bin");
    assert_eq!(row.local_path, "", "memory payloads carry an empty path");
    assert_eq!(row.total_bytes, "historian".len() as u64);
    assert_eq!(row.outcome, "completed");
    assert_eq!(row.error, None);
}

#[tokio::test]
async fn completed_download_history_carries_the_received_size() {
    // T030 live-leg finding 2026-12-08: a settled real pull recorded
    // total_bytes 0 forever — planned zero IS the download law, so the
    // row never learned its size. The settle now carries the engine's
    // absorbed bytes_done (the Downloaded receipt's payload len) — the
    // usage ledger's download lane reads THROUGH this value.
    let fake = Fake::new(vec![]);
    let sink = Arc::new(CaptureSink::default());
    let engine = EngineHandle::start_with_history(
        fake.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        sink.clone(),
    );
    let id = engine.enqueue(download_spec(1, "hist-dl.bin", sha1_hex(DOWNLOAD_BODY)));
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    let rows = sink.rows();
    assert_eq!(rows.len(), 1, "exactly one settle → exactly one sink call");
    assert_eq!(rows[0].kind, "download");
    assert_eq!(
        rows[0].total_bytes,
        DOWNLOAD_BODY.len() as u64,
        "the received size rides history — a completed pull must count"
    );
    assert_eq!(rows[0].outcome, "completed");
}

#[tokio::test]
async fn cancelled_queued_jobs_get_rows_and_paused_ones_do_not() {
    let fake = Fake::new(vec![]);
    let sink = Arc::new(CaptureSink::default());
    let engine = EngineHandle::start_with_history(
        fake.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        sink.clone(),
    );
    let running_job = engine.enqueue(upload_spec(1, "hist-run.bin", b"run"));
    let queued_job = engine.enqueue(upload_spec(1, "hist-queued.bin", b"queued"));
    fake.wait_started(1, Duration::from_secs(5)).await;

    assert!(
        engine.cancel(queued_job),
        "queued-or-claimed cancel is always accepted"
    );
    assert!(
        engine.pause(running_job),
        "running pause is a state request"
    );

    // The claimed sibling is parked on the global budget permit; its
    // cancel lands at the NEXT checkpoint. Release the gate so A's op
    // finishes (checkpoint → Paused, no row) and B's permit arrives
    // (cancels before any op) — both settle asynchronously; poll for B's row.
    fake.release(1);
    let mut rows = sink.rows();
    let deadline = Instant::now() + Duration::from_secs(5);
    while rows.is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(2)).await;
        rows = sink.rows();
    }
    assert_eq!(rows[0].job_id, queued_job);
    assert_eq!(rows[0].outcome, "cancelled");
    assert_eq!(rows[0].remote_key, "hist-queued.bin");
}

#[tokio::test]
async fn failed_jobs_carry_the_error_text_into_history() {
    let fake = Fake::new(vec![crate::ConnectionError::B2 {
        status: 401,
        code: "unauthorized".to_string(),
        message: "bad key for history".to_string(),
        retry_after: None,
    }]);
    let sink = Arc::new(CaptureSink::default());
    let engine = EngineHandle::start_with_history(
        fake.clone(),
        test_budgets(2, 1),
        no_retry(),
        256,
        sink.clone(),
    );
    let id = engine.enqueue(upload_spec(1, "hist-fail.bin", b"payload"));
    fake.release(1);
    engine.settled(id).await;

    let rows = sink.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "failed");
    assert_eq!(rows[0].job_id, id);
    assert!(rows[0].error.as_deref().unwrap().contains("unauthorized"));
}

#[tokio::test]
async fn requeued_jobs_record_every_run_engine_side() {
    let fake = Fake::new(vec![crate::ConnectionError::Transport {
        message: "disk hiccup".to_string(),
    }]);
    let sink = Arc::new(CaptureSink::default());
    let engine = EngineHandle::start_with_history(
        fake.clone(),
        test_budgets(2, 1),
        no_retry(),
        256,
        sink.clone(),
    );
    let id = engine.enqueue(upload_spec(1, "hist-retry.bin", b"again"));
    fake.release(1);
    engine.settled(id).await;
    assert_eq!(sink.rows().len(), 1, "the failed run recorded");

    assert!(engine.requeue(id), "failed jobs requeue");
    fake.release(1);
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);

    let rows = sink.rows();
    assert_eq!(
        rows.len(),
        2,
        "each run records engine-side; the db layer dedupes by job_id (upsert)"
    );
    assert_eq!(rows[0].outcome, "failed");
    assert_eq!(rows[1].outcome, "completed");
    assert_eq!(rows[0].job_id, rows[1].job_id);
}

// ---------------------------------------------------------------------
// T011 slice 1: durable checkpoints + in-process restart. Process death
// is simulated by DROPPING the engine handle + executor and building a
// fresh engine pair from the same checkpoint sink — zero in-memory
// assumption: recovery reconciles purely from the sink.
// ---------------------------------------------------------------------

fn multipart_src(tag: &str, parts: usize, part_len: u64) -> (std::path::PathBuf, Vec<u8>) {
    let dir = tmp_dir(tag);
    let path = dir.join("big.bin");
    let payload: Vec<u8> = (0..(parts as u64 * part_len) as usize)
        .map(|i| (i % 251) as u8)
        .collect();
    std::fs::write(&path, &payload).expect("multipart source written");
    (path, payload)
}

/// The money test of slice 1: a multipart upload whose process dies after
/// part 1 was acknowledged and absorbed (part 2 parked, unreleased)
/// recovers as Paused WITH its progress and resumes AT THE NEXT PART —
/// no start, no re-roll of part 1 on the new engine's wire trace.
#[tokio::test]
async fn restarted_engine_resumes_multipart_at_the_next_part() {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());
    let (path, payload) = multipart_src("t011-mid-kill", 3, 500);
    let part1_digest = sha1_hex(&payload[..500]);

    // Engine A: three parts planned. start + part 1 released; part 2's op
    // enters but parks at the turnstile — never released, so the drop
    // cannot complete anything further.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(3, 3),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(upload_large_spec_file(
        1,
        "big.bin",
        &path,
        payload.len() as u64,
        500,
        sha1_hex(&payload),
    ));
    fake.release(2); // start + part 1 only
    assert!(
        fake.wait_started(2, Duration::from_secs(5)).await,
        "start + part 1 both entered"
    );
    // The absorb persists synchronously — poll until the shell carries the
    // server-acknowledged part-1 digest (part-1 receipt is durable).
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if sink
            .payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains(&part1_digest))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(
        sink.payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains(&part1_digest)),
        "part 1's receipt must be durable before the kill"
    );
    drop(engine); // process death mid-park on part 2

    // Recover on new engine + fresh executor purely from the sink.
    let fake2 = Fake::new(vec![]);
    // The new executor never sees part 1 (it is IN the recovered shell):
    // seed its byte table so the finish receipt echoes the real whole-file
    // size (B2 echoes the assembled file's true size).
    fake2.seed_part_bytes(&[(1, 500)]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(3, 3),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1, "exactly the killed job resurfaces");
    assert!(
        matches!(&outcomes[0].action, RecoveryAction::ResumedAsPaused),
        "a disk-sourced killed multipart is resumable: {:?}",
        outcomes[0].action
    );
    let snap = engine2.snapshot(id).expect("recovered into the jobs map");
    assert_eq!(snap.state, crate::engine::JobState::Paused);
    assert_eq!(
        snap.bytes_done, 500,
        "recovered progress = part 1's plan bytes"
    );
    assert_eq!(
        history.rows().len(),
        0,
        "no history row: the job is not settled"
    );
    assert_eq!(
        sink.len(),
        1,
        "the ledger row stays while the job is unfinished"
    );

    // Resume: initial persist upserts the same shell, then the task
    // re-stages from part 2 (file id + part 1 ride the restored shell).
    assert!(engine2.resume(id), "a recovered Paused job resumes");
    fake2.release(3); // part 2 + part 3 + finish — NO start, NO part 1
    let snap2 = engine2.settled(id).await;
    assert_eq!(snap2.state, crate::engine::JobState::Done);
    assert_eq!(snap2.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(
        fake2.started_tags(),
        vec![
            "part:2:500".to_string(),
            "part:3:500".to_string(),
            "finish:4_zfake1:3".to_string(),
        ],
        "a resumed multipart continues AT the next part — start and part 1 never re-run"
    );
    assert_eq!(
        fake2.finish_arrays(),
        vec![vec![
            part1_digest.clone(),
            sha1_hex(&payload[500..1_000]),
            sha1_hex(&payload[1_000..]),
        ]],
        "the finish carries the RESTORED part-1 digest from the shell"
    );
    assert_eq!(sink.len(), 0, "settled = ledger + shell cleared");
    assert_eq!(
        history
            .rows()
            .iter()
            .map(|r| (r.job_id, r.outcome.clone()))
            .collect::<Vec<_>>(),
        vec![(id, "completed".to_owned())],
        "the resumed job records exactly one history row"
    );

    // Fresh enqueue mints ABOVE the recovery ceiling: ids never reused.
    let id_probe = engine2.enqueue(upload_spec(1, "probe.bin", b"probe"));
    assert_eq!(id_probe, id + 1, "fresh ids continue above recovered ids");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// The pre-op law: the initial checkpoint (ledger row + shell) lands
/// BEFORE the first op runs — a process death with the op merely parked
/// leaves resumable state, and the resumed job replays from the very
/// start (no wire state existed to keep).
#[tokio::test]
async fn checkpoints_land_before_the_first_op_and_park_kills_resume_fully() {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let sink = Arc::new(MemoryCheckpoints::new());
    let (path, payload) = multipart_src("t011-park-kill", 2, 400);

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(2, 2),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(upload_large_spec_file(
        1,
        "big.bin",
        &path,
        payload.len() as u64,
        400,
        sha1_hex(&payload),
    ));
    // Nothing released: the start op parks inside the executor, yet the
    // initial persist is budget- and op-independent.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && sink.is_empty() {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert_eq!(
        sink.len(),
        1,
        "initial checkpoint landed while still parked"
    );
    let shell = sink.payload_of(id).expect("shell landed");
    assert!(
        !shell.contains("4_zfake"),
        "no wire state in the shell — the op never completed"
    );
    drop(engine);

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(2, 2),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        outcomes[0].action,
        RecoveryAction::ResumedAsPaused
    ));
    assert_eq!(
        engine2.snapshot(id).unwrap().bytes_done,
        0,
        "nothing was durable yet — resumes from byte 0"
    );
    assert!(engine2.resume(id), "recovered job resumes");
    fake2.release(4); // start + part 1 + part 2 + finish — the full replay
    let snap = engine2.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(
        fake2.started_tags(),
        vec![
            "start:big.bin".to_string(),
            "part:1:400".to_string(),
            "part:2:400".to_string(),
            "finish:4_zfake1:2".to_string(),
        ],
        "a pre-op kill replays the whole op stream"
    );
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// A memory-PAYLOAD spec (upload source in RAM) is structurally
/// unresumable: recovery interrupts it loud — failed history row, both
/// rows cleared, NO cancel op (no half-built wire state existed yet).
#[tokio::test]
async fn memory_spec_recovery_interrupts_loud_and_clears_the_ledger() {
    use crate::engine::{MemoryCheckpoints, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(2, 2),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    let id = engine.enqueue(upload_spec(1, "ram.bin", b"ram-payload"));

    // The initial persist happened (it is spec-level, not op-level), but
    // the op never completed: kill before release.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && sink.is_empty() {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert_eq!(sink.len(), 1, "the memory spec too writes an initial shell");
    drop(engine);

    let (engine2, outcomes) = EngineHandle::recover_durable(
        Fake::new(vec![]),
        test_budgets(2, 2),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    let RecoveryAction::Interrupted { reason } = &outcomes[0].action else {
        panic!("memory payloads cannot resume: {:?}", outcomes[0].action);
    };
    assert!(
        reason.contains("in-memory payload"),
        "the reason explains WHY: {reason}"
    );
    assert!(
        engine2.snapshot(id).is_none(),
        "interrupted jobs do not enter the new engine's map"
    );
    assert_eq!(sink.len(), 0, "ledger + shell cleared at interruption");
    assert_eq!(
        history
            .rows()
            .iter()
            .map(|r| (r.job_id, r.outcome.clone()))
            .collect::<Vec<_>>(),
        vec![(id, "failed".to_owned())],
        "interrupted jobs settle failed loud"
    );
}

// ---------------------------------------------------------------- T011 slice 2

/// Common setup for the reconcile tests: a disk-sourced multipart whose
/// process dies after part 1 (the T011 slice-1 money setup), recovered on a
/// fresh engine as Paused. Returns the recovered engine, its fake, the sink,
/// the recovered job id, and the tmp dir to clean.
async fn kill_midparts_recover(
    tag: &str,
    history: Arc<dyn TransferHistory>,
) -> (
    EngineHandle<Fake>,
    Fake,
    Arc<crate::engine::MemoryCheckpoints>,
    u64,
    std::path::PathBuf,
) {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let sink = Arc::new(MemoryCheckpoints::new());
    let (path, payload) = multipart_src(tag, 3, 500);
    let part1_digest = sha1_hex(&payload[..500]);

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(3, 3),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(upload_large_spec_file(
        1,
        "big.bin",
        &path,
        payload.len() as u64,
        500,
        sha1_hex(&payload),
    ));
    fake.release(2); // start + part 1; part 2 parks forever
    assert!(fake.wait_started(2, Duration::from_secs(5)).await);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if sink
            .payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains(&part1_digest))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    drop(engine); // process death mid-park on part 2

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(3, 3),
        no_retry(),
        256,
        history,
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(
        matches!(&outcomes[0].action, RecoveryAction::ResumedAsPaused),
        "the disk-sourced shell recovers Paused: {:?}",
        outcomes[0].action
    );
    // Deterministic minted id from engine A's fake: the shell carries it.
    let snap = engine2.snapshot(id).expect("recovered into the map");
    assert_eq!(snap.state, crate::engine::JobState::Paused);
    (engine2, fake2, sink, id, path)
}

/// The sweep at attach: a listed file id the Paused shell owns is SPARED
/// (owned, not orphaned), the unlisted orphan is cancelled through the FRESH
/// session id, and the shell's durable rows stay untouched.
#[tokio::test]
async fn reconcile_sweep_cancels_orphans_and_spares_owned_shells() {
    use crate::engine::NoopHistory;
    let (engine2, fake2, sink, id, path) =
        kill_midparts_recover("t011-reconcile-spare", Arc::new(NoopHistory)).await;

    // Server truth: the shell's file (4_zfake1) survived AND an orphan from
    // a dead boot is still on the wire. Both arrive in the listing.
    let orphan = UnfinishedFile {
        file_id: "4_zorphan".into(),
        file_name: "orphan.bin".into(),
        upload_timestamp: 2,
    };
    fake2.seed_unfinished(
        7,
        "bucket",
        vec![
            UnfinishedFile {
                file_id: "4_zfake1".into(),
                file_name: "big.bin".into(),
                upload_timestamp: 1,
            },
            orphan,
        ],
    );
    // The sweep's two ops pass the turnstile: list (index 0) + orphan
    // cancel (index 1) release together.
    fake2.release(2);
    engine2.recovery_reconcile(7).await;

    assert_eq!(
        fake2.started_tags(),
        vec![
            "list-unfinished:bucket".to_string(),
            "cancel:4_zorphan".to_string(),
        ],
        "one listing, exactly the orphan cancelled — the Paused shell's file id is owned"
    );
    let snap = engine2.snapshot(id).expect("the job stays");
    assert_eq!(
        snap.state,
        crate::engine::JobState::Paused,
        "a listed file id stays Paused (resumable)"
    );
    assert_eq!(snap.bytes_done, 500, "the shell's progress is untouched");
    assert_eq!(sink.len(), 1, "unfinished work keeps both durable rows");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// Server state gone: the bucket no longer lists the shell's file id —
/// the recovered Paused job settles FAILED loud (the Paused→Failed law),
/// history row + both rows cleared, and NO cancel rides for the dead id
/// (nothing exists server-side to cancel). Requeue after this failure
/// starts fresh.
#[tokio::test]
async fn reconcile_fails_loud_when_the_bucket_no_longer_lists_the_shell() {
    let history = Arc::new(CaptureSink::default());
    let (engine2, fake2, sink, id, path) =
        kill_midparts_recover("t011-reconcile-dead", history.clone()).await;
    fake2.release(1); // the listing op only
    engine2.recovery_reconcile(7).await; // nothing seeded → empty listing

    let snap = engine2.snapshot(id).expect("the job stays (Failed)");
    assert_eq!(snap.state, crate::engine::JobState::Failed);
    assert!(
        snap.has_failed_with("server state gone"),
        "the reason names the missing server state: {:?}",
        snap.outcome
    );
    assert!(
        snap.has_failed_with("4_zfake1"),
        "the reason carries the vanished file id: {:?}",
        snap.outcome
    );
    assert_eq!(
        fake2.started_tags(),
        vec!["list-unfinished:bucket".to_string()],
        "no cancel for the dead id — the server has nothing to cancel"
    );
    assert_eq!(
        history
            .rows()
            .iter()
            .map(|r| (r.job_id, r.outcome.clone()))
            .collect::<Vec<_>>(),
        vec![(id, "failed".to_owned())],
        "the failure writes exactly one history row"
    );
    assert_eq!(sink.len(), 0, "both durable rows cleared at the flip");
    // Id continuity across the failed job: fresh enqueues mint above it.
    let id_probe = engine2.enqueue(upload_spec(1, "probe.bin", b"probe"));
    assert_eq!(id_probe, id + 1);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// A failed listing keeps the target pending for the NEXT attach — the
/// reconcile is retried, never dropped (the user may first reconnect an
/// unrelated bucket whose session cannot list this one).
#[tokio::test]
async fn reconcile_listing_failure_keeps_the_target_for_the_next_attach() {
    let history = Arc::new(CaptureSink::default());
    let (engine2, fake2, sink, id, path) =
        kill_midparts_recover("t011-reconcile-retry", history.clone()).await;
    let _ = history;

    // First attach: the listing op fails loud (plan-staged).
    fake2.stage_failure(ConnectionError::InvalidResponse {
        what: "mock: listing rejected".into(),
    });
    fake2.release(1);
    engine2.recovery_reconcile(7).await;
    assert_eq!(
        engine2.snapshot(id).unwrap().state,
        crate::engine::JobState::Paused,
        "no flip without a listing — the target is pending, not dead"
    );
    assert_eq!(sink.len(), 1, "the durable rows stay while unreconciled");
    assert_eq!(
        fake2.started_tags(),
        vec!["list-unfinished:bucket".to_string()],
        "the failed listing ran exactly once"
    );

    // Second attach (same sweep fn — the parked target retries): the empty
    // listing flips the dead shell loud, and the pending set drains.
    fake2.release(1);
    engine2.recovery_reconcile(7).await;
    let snap = engine2.snapshot(id).unwrap();
    assert_eq!(
        snap.state,
        crate::engine::JobState::Failed,
        "the retry swept the target and enforced server-state gone"
    );
    assert_eq!(
        fake2.started_tags(),
        vec!["list-unfinished:bucket".to_string(); 2],
        "list + retried list"
    );
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// The flip is strictly state-guarded: a job the user already RESUMED
/// between the scan and the sweep is never flipped by it (Paused-only) —
/// its own wire ops own any failure. Called directly on the engine's inner
/// (the same fn the sweep uses) while the resumed job is Running at the
/// gate — proof that a non-Paused record no-ops silently.
#[tokio::test]
async fn reconcile_flip_spares_already_resumed_jobs() {
    use crate::engine::NoopHistory;
    let (engine2, _fake2, sink, id, path) =
        kill_midparts_recover("t011-reconcile-resume-guard", Arc::new(NoopHistory)).await;

    // Resume FIRST: the job's task claims and parks on part 2 (Running).
    assert!(engine2.resume(id), "a recovered Paused job resumes");
    wait_state(
        &engine2,
        id,
        crate::engine::JobState::Running,
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(sink.len(), 1, "the resumed job re-persisted its shell");

    // The sweep-side flip: Paused-only. The job is Running — no-op.
    crate::engine::core::finish_paused_reconcile(
        &engine2.inner,
        id,
        "4_zfake1",
        "server state gone: test probe".to_owned(),
    );
    assert_eq!(
        engine2.snapshot(id).unwrap().state,
        crate::engine::JobState::Running,
        "resumed work is never flipped by the reconcile"
    );
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// Interrupted rows seed the sweep too: a memory-payload multipart
/// (structurally unresumable) that already STARTED leaves half-built wire
/// state the interrupt path does NOT cancel (a persisted connection id
/// cannot address the wire after death) — the attach-time sweep cancels
/// it as an orphan through the fresh session id.
#[tokio::test]
async fn reconcile_sweeps_the_interrupted_rows_wire_state() {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());
    let payload: Vec<u8> = (0..1500usize).map(|i| (i % 251) as u8).collect();

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(3, 3),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(upload_large_spec(
        1,
        "ram.bin",
        &payload,
        500,
        Some(sha1_hex(&payload)),
    ));
    fake.release(2); // start + part 1 — wire state exists before the kill
    assert!(fake.wait_started(2, Duration::from_secs(5)).await);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !sink.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    drop(engine);

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(3, 3),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    let RecoveryAction::Interrupted { reason } = &outcomes[0].action else {
        panic!("memory payloads cannot resume: {:?}", outcomes[0].action);
    };
    assert!(reason.contains("in-memory payload"), "{reason}");
    assert!(
        engine2.snapshot(id).is_none(),
        "interrupted rows never enter the map"
    );

    // Server truth: the interrupted file is STILL unfinished — the sweep
    // must cancel it (the interrupt path left it alone).
    fake2.seed_unfinished(
        7,
        "bucket",
        vec![UnfinishedFile {
            file_id: "4_zfake1".into(),
            file_name: "ram.bin".into(),
            upload_timestamp: 1,
        }],
    );
    fake2.release(2);
    engine2.recovery_reconcile(7).await;
    assert_eq!(
        fake2.started_tags(),
        vec![
            "list-unfinished:bucket".to_string(),
            "cancel:4_zfake1".into(),
        ],
        "the interrupted half-built file is swept as an orphan via the fresh session"
    );
    assert_eq!(
        history
            .rows()
            .iter()
            .map(|r| (r.job_id, r.outcome.clone()))
            .collect::<Vec<_>>(),
        vec![(id, "failed".to_owned())],
        "the interrupt's own loud settle predates the sweep"
    );
}

// ---------------------------------------------------------------------
// T016 slice 2: server-side SLICED copies/moves (b2_copy_part). No bytes
// cross the engine: a started destination large file is filled by range
// copies, one receipt per part, then finished — and a move's delete leg
// runs LAST (after the finish). Progress rides the multipart ledger.
// ---------------------------------------------------------------------

/// A `CopyLarge` spec over `slices` (offset,len) pairs of a synthetic 5 GB+
/// source. The source name/id pair mirrors what a cache row would hold.
fn copy_large_spec(
    connection: u64,
    source_id: &str,
    source_name: &str,
    dest_name: &str,
    slices: &[(u64, u64)],
    delete_source: bool,
) -> JobSpec {
    let plan = slices
        .iter()
        .enumerate()
        .map(|(i, (offset, len))| PartSlice {
            number: (i + 1) as u32,
            offset: *offset,
            len: *len,
        })
        .collect::<Vec<_>>()
        .into();
    JobSpec::CopyLarge {
        connection_id: connection,
        bucket_id: "bucket-test".into(),
        source_file_id: source_id.into(),
        source_file_name: source_name.into(),
        dest_file_name: dest_name.into(),
        content_type: "application/pdf".into(),
        delete_source,
        plan,
        expected_bytes: slices.iter().map(|(_, len)| len).sum(),
    }
}

#[tokio::test]
async fn copy_large_plans_parts_in_order_finishes_then_deletes() {
    let fake = Fake::new(vec![]);
    let history = Arc::new(CaptureSink::default());
    let engine = EngineHandle::start_with_history(
        fake.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        history.clone(),
    );
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100), (200, 100)],
        true,
    ));

    // All five legs: start, 3 part copies, finish, delete. The engine
    // stages strictly one at a time; the delete is gated on the finish.
    fake.release(1);
    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "start staged"
    );
    fake.release(5); // parts 1..=3 + finish + delete
    let snap = engine.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));

    assert_eq!(
        fake.started_tags(),
        vec![
            "start:dst.big".to_string(),
            "copypart:1:0+100".to_string(),
            "copypart:2:100+100".to_string(),
            "copypart:3:200+100".to_string(),
            "finish:4_zfake1:3".to_string(),
            "delete:4_srcsliced:src.big".to_string(),
        ],
        "sliced copy: start → parts in order → finish → delete LAST"
    );
    assert_eq!(
        fake.finish_arrays(),
        vec![vec![
            "echo1".to_string(),
            "echo2".to_string(),
            "echo3".to_string(),
        ]],
        "the finish array carries the server-echoed part digests (no payload sha1 exists)"
    );
    assert_eq!(
        snap.bytes_done, 300,
        "multipart progress accumulates per part to the exact plan total"
    );

    let rows = history.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, "copy_large");
    assert_eq!(
        rows[0].remote_key, "dst.big",
        "history names the DESTINATION"
    );
    assert_eq!(rows[0].local_path, "dst.big");
    assert_eq!(rows[0].total_bytes, 300);
    assert_eq!(rows[0].outcome, "completed");
}

#[tokio::test]
async fn copy_large_pure_copy_settles_at_finish_without_a_delete() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100)],
        false,
    ));

    fake.release(1);
    assert!(fake.wait_started(1, Duration::from_secs(3)).await);
    fake.release(3); // parts + finish — NO delete leg
    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(
        fake.started_tags(),
        vec![
            "start:dst.big".to_string(),
            "copypart:1:0+100".to_string(),
            "copypart:2:100+100".to_string(),
            "finish:4_zfake1:2".to_string(),
        ],
        "a pure sliced copy never deletes the source"
    );
}

/// Slice-2 money test: process death after part 1's shell persist resumes
/// AT THE NEXT PART — no start, no re-roll of part 1, delete leg last.
#[tokio::test]
async fn restarted_engine_resumes_sliced_copy_at_the_next_part() {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());
    //
    // Engine A: start + part 1 released; part 2 parks unreleased.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100), (200, 100)],
        true,
    ));
    fake.release(2); // start + part 1
    assert!(
        fake.wait_started(2, Duration::from_secs(5)).await,
        "start + part 1 both entered"
    );
    // Part 1's receipt (the server-echo digest) must be durable first.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if sink
            .payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("echo1"))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(
        sink.payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("echo1")),
        "part 1's receipt must be durable before the kill"
    );
    assert!(
        sink.payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("copy_large")),
        "the sliced-copy spec lands under its own ledger kind"
    );
    drop(engine); // process death mid-park on part 2

    // Recover on a fresh engine + executor purely from the sink.
    let fake2 = Fake::new(vec![]);
    // The new executor never sees part 1 (it is IN the recovered shell):
    // seed the byte table so the finish receipt echoes the real total.
    fake2.seed_part_bytes(&[(1, 100)]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1, "exactly the killed job resurfaces");
    assert!(matches!(
        &outcomes[0].action,
        RecoveryAction::ResumedAsPaused
    ));
    let snap = engine2.snapshot(id).expect("recovered into the jobs map");
    assert_eq!(snap.state, crate::engine::JobState::Paused);
    assert_eq!(snap.bytes_done, 100, "recovered progress = part 1's bytes");

    // Resume: part 2 + part 3 + finish + delete — NO start, NO part 1.
    assert!(engine2.resume(id), "a recovered Paused job resumes");
    fake2.release(4);
    let snap2 = engine2.settled(id).await;
    assert_eq!(snap2.state, crate::engine::JobState::Done);
    assert_eq!(snap2.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(
        fake2.started_tags(),
        vec![
            "copypart:2:100+100".to_string(),
            "copypart:3:200+100".to_string(),
            "finish:4_zfake1:3".to_string(),
            "delete:4_srcsliced:src.big".to_string(),
        ],
        "a resumed sliced copy continues AT the next part and deletes LAST"
    );
    assert_eq!(
        fake2.finish_arrays(),
        vec![vec![
            "echo1".to_string(),
            "echo2".to_string(),
            "echo3".to_string(),
        ]],
        "the finish carries the RESTORED part-1 echo from the shell"
    );
    let rows = history.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, "copy_large");
    assert_eq!(rows[0].outcome, "completed");
}

/// The delete-flag persistence law: a kill BETWEEN the finish persist and
/// the delete absorb resumes at the DELETE leg alone (no wire re-work);
/// a kill AFTER the delete's own persist resumes at NOTHING (the shell
/// carries `deleted: true` — a move must never re-delete its source).
#[tokio::test]
async fn restarted_engine_resumes_sliced_move_at_the_delete_leg_when_finished() {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());
    // Two slices: ops = start, part 1, part 2, finish, delete.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100)],
        true,
    ));
    fake.release(4); // start + both parts + finish (delete still gated)
    assert!(
        fake.wait_started(4, Duration::from_secs(5)).await,
        "start + parts + finish entered"
    );
    // Poll until the shell carries the absorbed finish.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if sink
            .payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("\"finished\":true"))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(
        sink.payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("\"finished\":true")),
        "the finish must be durable before the kill"
    );
    drop(engine); // process death between finish persist and delete absorb

    let fake2 = Fake::new(vec![]);
    fake2.seed_part_bytes(&[(1, 100), (2, 100)]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        &outcomes[0].action,
        RecoveryAction::ResumedAsPaused
    ));
    assert!(engine2.resume(id), "a recovered Paused job resumes");
    fake2.release(1);
    let snap2 = engine2.settled(id).await;
    assert_eq!(snap2.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(
        fake2.started_tags(),
        vec!["delete:4_srcsliced:src.big".to_string()],
        "a finished killed move resumes at the DELETE leg only — no re-copy, no re-finish"
    );
}

#[tokio::test]
async fn restarted_engine_never_re_deletes_after_the_delete_landed() {
    use crate::engine::{MemoryCheckpoints, NoopHistory};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100)],
        true,
    ));
    fake.release(4); // start, both parts, finish — delete still gated
    assert!(
        fake.wait_started(4, Duration::from_secs(5)).await,
        "start + parts + finish entered"
    );
    // Park the job at the DELETE boundary: pause wins at the post-absorb
    // checkpoint, so the delete's shell persist lands while the job can
    // never settle-and-clear the shell (the kill window here is not a
    // race — the flag is durable while the job sits Paused).
    assert!(
        sink.payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("\"finished\":true")),
        "the finish is durable before the pause"
    );
    assert!(engine.pause(id), "pause accepted while running");
    fake.release(1); // the delete absorbs; the pause settles Paused after
    let snap = wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;
    assert_eq!(snap.state, crate::engine::JobState::Paused);
    // The flag is durable in the PAUSED shell — the law's whole point.
    assert!(
        sink.payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("\"deleted\":true")),
        "the move-leg flag persists"
    );
    drop(engine);

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(engine2.resume(id), "a recovered Paused job resumes");
    let snap2 = engine2.settled(id).await;
    assert_eq!(snap2.outcome, Some(crate::engine::JobOutcome::Completed));
    assert!(
        fake2.started_tags().is_empty(),
        "the recovered move has NOTHING left to stage: the deleted flag rode the shell"
    );
}

#[tokio::test]
async fn copy_large_cancel_mid_flow_cancels_the_destination_file() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(8, 8), no_retry(), 256);
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100)],
        false,
    ));
    // Mid-flow: start absorbed + parts parked; cancel at the boundary
    // settles Cancelled and cancels the DESTINATION (an unfinished large
    // file is orphan-swept otherwise — the move's source never deleted).
    fake.release(1);
    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "start staged"
    );
    assert!(engine.cancel(id), "cancel accepted while running");
    fake.release(3);
    let snap = engine.settled(id).await;
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Cancelled));
    let all_tags = fake.started_tags();
    let cancel_tags: Vec<String> = all_tags
        .iter()
        .filter(|t| t.starts_with("cancel:"))
        .cloned()
        .collect();
    assert_eq!(
        cancel_tags.len(),
        1,
        "exactly one server-side cancel of the unfinished destination: {all_tags:?}"
    );
    assert!(
        !all_tags.iter().any(|t| t.starts_with("delete:")),
        "a cancelled sliced move never deletes its source"
    );
}

#[tokio::test]
async fn copy_large_enqueue_reveals_exact_total_before_claim() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(2, 2), no_retry(), 64);
    let (_, mut rx) = engine.subscribe();
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100)],
        true,
    ));
    // No release: the pump has not run an op — the first two events are the
    // enqueue pair, and the reveal carries the plan's EXACT total.
    let queued = rx.recv().await.expect("first event");
    assert!(matches!(
        &*queued,
        TransferEvent::Queued { job_id, .. } if *job_id == id
    ));
    let reveal = rx.recv().await.expect("second event");
    assert!(matches!(
        &*reveal,
        TransferEvent::Progress {
            job_id: job,
            bytes_done: 0,
            bytes_total: 200,
        } if *job == id
    ));
}

/// Orphan-sweep ownership extends to SLICED copies: a CopyLarge Paused
/// shell's destination file id is OWNED — the reconcile lists the bucket's
/// unfinished large files and cancels every id that is NOT owned (the
/// half-filled copy would be destroyed by its own sweep otherwise).
#[tokio::test]
async fn reconcile_sweep_spares_an_owned_sliced_copy_destination() {
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(copy_large_spec(
        1,
        "4_srcsliced",
        "src.big",
        "dst.big",
        &[(0, 100), (100, 100)],
        false,
    ));
    fake.release(2); // start + part 1 (part 2 parks — mid-copy kill)
    assert!(fake.wait_started(2, Duration::from_secs(5)).await);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if sink
            .payload_of(id)
            .as_deref()
            .is_some_and(|shell| shell.contains("echo1"))
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(
        sink.payload_of(id).is_some(),
        "the shell must be durable before the kill"
    );
    drop(engine);

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(8, 8),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        &outcomes[0].action,
        RecoveryAction::ResumedAsPaused
    ));

    // Server truth: the owned destination (minted 4_zfake1) + an orphan.
    fake2.seed_unfinished(
        1,
        "bucket-test",
        vec![
            UnfinishedFile {
                file_id: "4_zfake1".into(),
                file_name: "dst.big".into(),
                upload_timestamp: 1,
            },
            UnfinishedFile {
                file_id: "4_zorphan2".into(),
                file_name: "orphan2.bin".into(),
                upload_timestamp: 2,
            },
        ],
    );
    fake2.release(2); // the listing + the orphan's cancel
    engine2.recovery_reconcile(1).await;
    assert_eq!(
        fake2.started_tags(),
        vec![
            "list-unfinished:bucket-test".to_string(),
            "cancel:4_zorphan2".into(),
        ],
        "the owned half-filled copy is spared; only the orphan is swept"
    );
}

#[tokio::test]
async fn killed_folder_move_lands_each_child_exactly_once_or_repeats_safely() {
    // T016 slice 3 — the folder-move crash audit itself. Three CopyMove
    // children (the server-side folder move is one batch of them). Each
    // child is enqueued or released only once the previous stage has fully
    // landed, pinning every role deterministically: child 1 flows through
    // copy+delete and settles; child 2 claims the freed budget and its COPY
    // is absorbed but its DELETE parks (killed there); child 3 — enqueued
    // only after child 2 claimed — stays queued on its INITIAL shell (the
    // persist precedes the budget acquire, so even queued-but-unclaimed
    // work was durable). Pinned laws: children resume at the COPY (never
    // the delete); a copy may repeat exactly once; a delete never does;
    // the end state is one settled history row per child under the SAME
    // job ids. The batch REGISTRY owns the grouping itself, the pre-persist
    // instant, and mid-fan-out kills — this audit pins the engine ledger's
    // guarantees underneath it.
    use crate::engine::{MemoryCheckpoints, RecoveryAction};
    let history = Arc::new(CaptureSink::default());
    let sink = Arc::new(MemoryCheckpoints::new());

    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    let c1 = engine.enqueue(copy_move_spec(1, "folder-a", true));
    assert!(fake.wait_started(1, Duration::from_secs(5)).await);
    let c2 = engine.enqueue(copy_move_spec(1, "folder-b", true));

    fake.release(1); // child 1's copy flows and absorbs; its delete parks
    assert!(fake.wait_started(2, Duration::from_secs(5)).await);
    fake.release(1); // child 1's delete flows; it settles; child 2 claims
    assert!(
        fake.wait_started(3, Duration::from_secs(5)).await,
        "child 2 claimed the freed budget and parked its copy"
    );
    let c3 = engine.enqueue(copy_move_spec(1, "folder-c", true));
    fake.release(1); // child 2's copy flows and absorbs; its delete parks
    assert!(
        fake.wait_started(4, Duration::from_secs(5)).await,
        "child 2's delete staged after its copy absorbed"
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let settled_ids = || {
        history
            .rows()
            .iter()
            .map(|r| (r.job_id, r.outcome.clone()))
            .collect::<Vec<_>>()
    };
    while Instant::now() < deadline {
        // child 1 fully settled (history + cleared ledger); both shells durable.
        if settled_ids().contains(&(c1, "completed".to_owned()))
            && sink.payload_of(c1).is_none()
            && sink.payload_of(c2).is_some()
            && sink.payload_of(c3).is_some()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert!(
        settled_ids().contains(&(c1, "completed".to_owned())) && sink.payload_of(c1).is_none(),
        "child 1 fully settled (history row + cleared ledger) at the kill"
    );
    assert!(sink.payload_of(c2).is_some(), "child 2's shell is durable");

    drop(engine); // process death: child 2's delete parked, child 3 queued

    // Kill-window audit: TWO durable shells — child 2's (absorbed copy)
    // and child 3's INITIAL shell — and NO trace of anything else.
    assert_eq!(sink.len(), 2, "child 1 cleared at settle; 2 and 3 durable");
    assert_eq!(
        settled_ids(),
        vec![(c1, "completed".to_owned())],
        "exactly one settled child at the kill"
    );

    // Recover on a fresh engine: BOTH children resurface as Paused
    // resumables — child 2's absorbed-copy shell and child 3's initial
    // shell. (The pre-persist instant and the grouping itself are the
    // facade registry's job, not the engine ledger's.)
    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        history.clone(),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 2, "both durable children resurface");
    assert_eq!(outcomes[0].job_id, c2);
    assert_eq!(outcomes[1].job_id, c3);
    assert!(
        outcomes
            .iter()
            .all(|o| matches!(&o.action, RecoveryAction::ResumedAsPaused))
    );

    // Resume child 2: a fresh CopyMoveProgress restarts AT the copy.
    assert!(engine2.resume(c2), "recovered child resumes");
    assert!(fake2.wait_started(1, Duration::from_secs(5)).await);
    fake2.release(2); // re-copy + delete flow; child 2 settles
    let snap2 = engine2.settled(c2).await;
    assert_eq!(snap2.state, crate::engine::JobState::Done);

    // Child 3 rehydrated Paused as well — the resume path carries it to
    // the same end state under the SAME job id (no re-enqueue needed).
    assert!(engine2.resume(c3), "the recovered queued child resumes");
    assert!(
        fake2.wait_started(3, Duration::from_secs(5)).await,
        "child 3's copy parked after child 2 settled"
    );
    fake2.release(2); // copy + delete flow; child 3 settles
    let snap3 = engine2.settled(c3).await;
    assert_eq!(snap3.state, crate::engine::JobState::Done);

    // End-state audit across both "processes" — exact tag lists:
    assert_eq!(
        fake.started_tags(),
        vec![
            "copy:4_folder-a\u{2192}folder-a-dest.txt".to_string(),
            "delete:4_folder-a:folder-a.txt".to_string(),
            "copy:4_folder-b\u{2192}folder-b-dest.txt".to_string(),
            "delete:4_folder-b:folder-b.txt".to_string(),
        ],
        "fake 1: child 1 executed both legs; child 2's delete only STAGED          (started records at op entry — it was killed parked, never executed)"
    );
    assert_eq!(
        fake2.started_tags(),
        vec![
            "copy:4_folder-b\u{2192}folder-b-dest.txt".to_string(),
            "delete:4_folder-b:folder-b.txt".to_string(),
            "copy:4_folder-c\u{2192}folder-c-dest.txt".to_string(),
            "delete:4_folder-c:folder-c.txt".to_string(),
        ],
        "fake 2: the resumed copy re-ran exactly once (accumulation, not          loss); the delete executed exactly once — NEVER re-deleted"
    );
    assert_eq!(sink.len(), 0, "everything settled: the ledger is clear");
    let mut settled_ids: Vec<(u64, String)> = history
        .rows()
        .iter()
        .map(|r| (r.job_id, r.outcome.clone()))
        .collect();
    settled_ids.sort();
    assert_eq!(
        settled_ids,
        vec![
            (c1, "completed".to_owned()),
            (c2, "completed".to_owned()),
            (c3, "completed".to_owned()),
        ],
        "the folder move's end state: one settled history row per child, \
         same job ids across the kill"
    );
}

// ----------------------------------------------------- T028 slice 3: trash

fn trash_move_spec(delete_source_stack: Vec<(&str, &str, u64)>) -> JobSpec {
    // Wire order newest-first; row 0 is the head (content copy source).
    let (head_id, _, _) = delete_source_stack[0];
    JobSpec::TrashMove {
        connection_id: 1,
        bucket_id: "bucket-test".into(),
        source_file_id: head_id.into(),
        source_file_name: "docs/report.txt".into(),
        dest_file_name: "trash/docs/report.txt".into(),
        expected_sha1: None,
        expected_bytes: None,
        targets: delete_source_stack
            .iter()
            .map(|(id, name, bytes)| DeleteTarget {
                file_id: (*id).into(),
                file_name: (*name).into(),
                bytes: *bytes,
            })
            .collect::<Vec<_>>()
            .into(),
    }
}

fn trash_plan() -> Vec<(&'static str, &'static str, u64)> {
    // Head + one older version + the stack's hide marker, wire order.
    vec![
        ("4_head", "docs/report.txt", 200),
        ("4_v2", "docs/report.txt", 150),
        ("4_m_marker", "docs/report.txt", 0),
    ]
}

#[tokio::test]
async fn trash_move_copies_first_then_deletes_whole_stack_in_order() {
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(trash_move_spec(trash_plan()));

    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    // The delete may not stage before the copy receipt is absorbed
    // (park-then-destroy law: bytes parked first).
    let tags_mid = started_tags_containing(&fake, "docs/report.txt");
    assert!(
        tags_mid.iter().all(|t| t.starts_with("copy:")),
        "no delete before absorb: {tags_mid:?}"
    );
    fake.release(1);
    assert!(fake.wait_started(2, Duration::from_secs(3)).await);
    fake.release(2);
    assert!(fake.wait_started(3, Duration::from_secs(3)).await);
    fake.release(3);
    assert!(fake.wait_started(4, Duration::from_secs(3)).await);
    fake.release(4);
    let snap = engine.settled(id).await;

    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    let tags = started_tags_containing(&fake, "docs/report.txt");
    assert_eq!(tags.len(), 4, "copy + whole stack: {tags:?}");
    assert!(
        tags[0].starts_with("copy:") && tags[0].contains("trash/docs/report.txt"),
        "leg 1 = the trash copy: {tags:?}"
    );
    // Frozen-plan order: head first, then v2, then the marker — all named
    // by the ORIGINAL key in the delete tag (the wire file_name).
    assert!(tags[1].contains("4_head:"), "{tags:?}");
    assert!(tags[2].contains("4_v2:"), "{tags:?}");
    assert!(
        tags[3].contains("4_m_marker:"),
        "markers ride along: {tags:?}"
    );
    assert_eq!(fake.calls(), 4);

    // Bytes law: the copy leg's receipt sets (fake body len); the non-head
    // deletes accumulate their target bytes; the head delete adds nothing
    // (its bytes were the copy's). Total = copy receipt + v2's 150.
    let copy_receipt_bytes = "4_head:copied".len() as u64;
    assert_eq!(snap.bytes_done, copy_receipt_bytes + 150);
}

#[tokio::test]
async fn trash_move_not_found_crash_window_is_absorbed_and_continues() {
    // The same tolerance perm-delete carries: a not_found for the STAGED
    // target (version already gone) absorbs honestly and the job moves on
    // — the trash copy itself still stands.
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start(fake.clone(), test_budgets(1, 1), no_retry(), 256);
    let id = engine.enqueue(trash_move_spec(trash_plan()));

    assert!(
        fake.wait_started(1, Duration::from_secs(3)).await,
        "copy staged"
    );
    fake.release(1);
    assert!(fake.wait_started(2, Duration::from_secs(3)).await);
    fake.stage_failure(b2(400, "not_found", None));
    fake.release(2);
    assert!(fake.wait_started(3, Duration::from_secs(3)).await);
    fake.release(3);
    assert!(fake.wait_started(4, Duration::from_secs(3)).await);
    fake.release(4);
    let snap = engine.settled(id).await;

    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));
    assert_eq!(
        fake.calls(),
        4,
        "copy + 2 deletes + pre-gone absorbed: no retry storm"
    );
}

#[tokio::test]
async fn trash_move_kill_resumes_at_copy_with_delete_shell_intact() {
    // Restart-at-copy (CopyMove law) + delete-shell resume (DeleteVersions
    // law): a kill before v2's delete persists recovers on a fresh engine
    // with a RE-COPY (one benign extra trash version) and deletes ONLY
    // the not-yet-absorbed tail — never re-deletes the head.
    use crate::engine::{MemoryCheckpoints, NoopHistory, RecoveryAction};
    let sink = Arc::new(MemoryCheckpoints::new());
    let fake = Fake::new(vec![]);
    let engine = EngineHandle::start_durable(
        fake.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    let id = engine.enqueue(trash_move_spec(trash_plan()));

    // Absorb the copy + the head delete; kill before the tail.
    assert!(fake.wait_started(1, Duration::from_secs(3)).await);
    fake.release(1);
    assert!(fake.wait_started(2, Duration::from_secs(3)).await);
    fake.release(1); // head's turnstile passes; v2 stays gated
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(engine); // kill mid-stack (head's receipt absorbed before drop)

    let fake2 = Fake::new(vec![]);
    let (engine2, outcomes) = EngineHandle::recover_durable(
        fake2.clone(),
        test_budgets(1, 1),
        no_retry(),
        256,
        Arc::new(NoopHistory),
        sink.clone(),
    );
    assert_eq!(outcomes.len(), 1);
    assert!(matches!(
        outcomes[0].action,
        RecoveryAction::ResumedAsPaused
    ));
    assert!(engine2.resume(id), "recovered trash job resumes");
    // Pass the whole resumed turnstile (copy index 0, then the tail).
    fake2.release(3);
    let snap = engine2.settled(id).await;
    assert_eq!(snap.state, crate::engine::JobState::Done);
    assert_eq!(snap.outcome, Some(crate::engine::JobOutcome::Completed));

    // The NEW executor's delete list only ever saw the TAIL — the head's
    // delete lives in the absorb shell; the re-copy is NOT a delete. The
    // exactly once across the whole history (absorbed before the kill;
    // recovery never re-walks the frozen plan).
    let tail: Vec<String> = fake2
        .copied_source_ids()
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(
        tail,
        vec!["4_v2".to_string(), "4_m_marker".to_string()],
        "head stays in the shell; only the gated tail runs"
    );
}
