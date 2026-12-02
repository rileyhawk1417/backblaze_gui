//! Engine tests (T010 slice 1) — fake executors only (client-agnostic law).
//!
//! Concurrency is made exactly observable with a gate wave: every
//! `execute()` awaits one semaphore permit, so the test releases ops in
//! waves and "running" counts are deterministic — no sleeps-in-the-assert,
//! timeout waits are only used for NEGATIVE cap assertions.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha1::{Digest, Sha1};
use tokio::sync::Semaphore;

use crate::ConnectionError;
use crate::engine::{BudgetConfig, Budgets};
use crate::engine::{
    EngineHandle, JobSpec, OpFuture, OpReceipt, PayloadSource, ProgressReporter, RetryPolicy,
    TransferEvent, TransferOp, TransferOpExecutor,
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
    gate: Semaphore,
    /// Payloads the fake was handed, in arrival order — disk-source tests
    /// assert the engine reads and sends the file's bytes.
    payloads: Mutex<Vec<Arc<Vec<u8>>>>,
    plans: Mutex<Vec<ConnectionError>>,
    started: Mutex<Vec<(u64, String)>>,
    calls: AtomicU32,
    running: AtomicU64,
}

impl Fake {
    fn new(plans: Vec<ConnectionError>) -> Fake {
        Fake {
            shared: Arc::new(FakeShared {
                gate: Semaphore::new(0),
                payloads: Mutex::new(Vec::new()),
                plans: Mutex::new(plans),
                started: Mutex::new(Vec::new()),
                calls: AtomicU32::new(0),
                running: AtomicU64::new(0),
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

    /// Let exactly `n` currently-running ops finish.
    fn release(&self, n: usize) {
        self.shared.gate.add_permits(n);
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
    fn execute(&self, op: TransferOp, _progress: ProgressReporter) -> OpFuture {
        let shared = Arc::clone(&self.shared);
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
                TransferOp::CancelUpload { connection_id, .. } => {
                    (*connection_id, "cancel".to_string())
                }
            };
            shared
                .started
                .lock()
                .expect("fake: started")
                .push((connection, tag));
            shared.calls.fetch_add(1, Ordering::SeqCst);
            shared.running.fetch_add(1, Ordering::SeqCst);
            let _permit = shared.gate.acquire().await.expect("fake: gate open");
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
                TransferOp::CancelUpload { .. } => Ok(OpReceipt::Cancelled { acknowledged: true }),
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

    // Checkpoint settles Paused once the in-flight op finishes.
    fake.release(1);
    wait_state(
        &engine,
        id,
        crate::engine::JobState::Paused,
        Duration::from_secs(3),
    )
    .await;

    assert!(engine.resume(id), "resume a paused job");
    // The permit capacity persisted after the first op dropped its
    // semaphore permit, so the re-run can complete between polls — prove
    // progress by started-count, not the exact running snapshot.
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
        source: PayloadSource::File(path.clone()),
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
