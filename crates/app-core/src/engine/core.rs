//! Engine core (T010 slice 1): queue pump, per-job tasks, checkpoints,
//! retry loop, integrity verification.
//!
//! Structure laws (task file + plan §9 + D2):
//! - **One task per job**, not a worker pool: a job blocks on its budget
//!   permits; tokio tasks are cheap and block-wait never starves others.
//! - **Checkpoints, not interrupts:** pause/cancel land at op boundaries.
//!   The engine never aborts an in-flight op (slice-1 law; multipart gets
//!   per-part checkpoints in slice 3).
//! - **Permits are scope-owned:** budget permits drop when the job task
//!   returns — no manual release path exists to get wrong.
//! - **Failed-op replay honors the taxonomy** (retry.rs): the client
//!   already handled rate limits + auth internally; the engine never
//!   double-retries those.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha1::{Digest, Sha1};
use tokio::sync::Notify;

use crate::ConnectionError;

use super::budget::{BudgetPermit, Budgets};
use super::events::{EventBus, TransferEvent};
use super::executor::{OpReceipt, ProgressReporter, TransferOp, TransferOpExecutor};
use super::job::{JobId, JobOutcome, JobSnapshot, JobSpec, JobState, PayloadSource};
use super::retry::RetryPolicy;

/// Cheap shared control surface. State reads (`snapshot`, `subscribe`, …)
/// are sync — they lock briefly, never await. `start()` must run inside a
/// tokio context (facade runtime, tests, or a headless `#[tokio::main]`);
/// the engine spawns on the caller's runtime, never a runtime of its own
/// (connection.rs law 1 — one runtime per process once reqwest enters play
/// in slice 2).
pub struct EngineHandle<E: TransferOpExecutor + 'static> {
    inner: Arc<EngineInner<E>>,
}

struct EngineInner<E: TransferOpExecutor> {
    executor: Arc<E>,
    budgets: Budgets,
    events: EventBus,
    retry: RetryPolicy,
    jobs: Mutex<HashMap<JobId, JobRecord>>,
    seq: AtomicU64,
    /// Wake signal for the queue pump.
    pump: Notify,
}

struct JobRecord {
    spec: JobSpec,
    state: JobState,
    outcome: Option<JobOutcome>,
    bytes_done: u64,
    /// Total execute() calls for this job (original attempt + replays).
    attempts: u32,
}

impl<E: TransferOpExecutor + 'static> EngineHandle<E> {
    /// Start the engine on the current tokio context.
    pub fn start(
        executor: E,
        budgets: Budgets,
        retry: RetryPolicy,
        event_capacity: usize,
    ) -> EngineHandle<E> {
        let inner = Arc::new(EngineInner {
            executor: Arc::new(executor),
            budgets,
            events: EventBus::new(event_capacity),
            retry,
            jobs: Mutex::new(HashMap::new()),
            seq: AtomicU64::new(0),
            pump: Notify::new(),
        });
        let handle = EngineHandle { inner };
        let pump_inner: Arc<EngineInner<E>> = handle.inner.clone();
        tokio::spawn(pump_loop(pump_inner));
        handle
    }
}

impl<E: TransferOpExecutor> EngineHandle<E> {
    /// Queue a new job. Sync on purpose (no awaits): FFI-friendly later.
    pub fn enqueue(&self, spec: JobSpec) -> JobId {
        let id = self
            .inner
            .seq
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        let connection_id = spec.connection_id();
        let name = spec.name().to_owned();
        let kind = spec.kind();
        {
            let mut jobs = self.inner.jobs.lock().expect("engine: jobs lock");
            jobs.insert(
                id,
                JobRecord {
                    spec,
                    state: JobState::Queued,
                    outcome: None,
                    bytes_done: 0,
                    attempts: 0,
                },
            );
        }
        self.inner.events.publish(Arc::new(TransferEvent::Queued {
            job_id: id,
            connection_id,
            name,
            kind,
        }));
        self.inner.pump.notify_one();
        id
    }

    /// Request pause (checkpoint law: takes effect at the next boundary).
    /// False for unknown jobs or settled ones.
    ///
    /// Queued jobs have no task yet, so pausing settles them inline
    /// (`Queued → Pausing → Paused`, both transitions published) — the pump
    /// never claims `Pausing`, so a task-side settle would never happen.
    pub fn pause(&self, job_id: JobId) -> bool {
        if self.stop_queued_job(job_id, None).is_some() {
            return true;
        }
        self.request_state(job_id, JobState::Pausing).is_some()
    }

    /// Resume a `Paused` job (back to `Queued`; the pump re-spawns it).
    pub fn resume(&self, job_id: JobId) -> bool {
        let moved = {
            let mut jobs = self.inner.jobs.lock().expect("engine: jobs lock");
            match jobs.get_mut(&job_id) {
                Some(record) if record.state == JobState::Paused => {
                    record.state = JobState::Queued;
                    true
                }
                _ => false,
            }
        };
        if moved {
            self.inner
                .events
                .publish(Arc::new(TransferEvent::StateChanged {
                    job_id,
                    from: JobState::Paused,
                    to: JobState::Queued,
                }));
            self.inner.pump.notify_one();
        }
        moved
    }

    /// Request cancel. Accepted while the job exists and is active; takes
    /// effect at the next checkpoint (or before the op ever starts).
    ///
    /// Queued jobs settle inline (see `pause`): zero executor calls is the
    /// guarantee the cancel-before-start test pins.
    pub fn cancel(&self, job_id: JobId) -> bool {
        if self
            .stop_queued_job(job_id, Some(JobOutcome::Cancelled))
            .is_some()
        {
            return true;
        }
        self.request_state(job_id, JobState::Cancelling).is_some()
    }

    /// Re-queue a failed job (manual by design in slice 1 — auto-requeue
    /// of jobs arrives with T011 resume state).
    pub fn requeue(&self, job_id: JobId) -> bool {
        let queued = self.request_state(job_id, JobState::Queued).is_some();
        if queued {
            // The pump is asleep — it must hear about the Queued job.
            self.inner.pump.notify_one();
        }
        queued
    }

    /// Settle a job that is still unclaimed (`Queued`) — inline pause or
    /// cancel: no task exists to own the lifecycle, so the caller does.
    /// Two transitions are published so the published chain stays legal.
    /// `outcome`: `Cancelled` for cancel, `None` marker for pause.
    fn stop_queued_job(&self, job_id: JobId, outcome: Option<JobOutcome>) -> Option<()> {
        let mut jobs = self.inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs.get_mut(&job_id)?;
        if record.state != JobState::Queued {
            return None; // claimed (or settled) — a task owns the lifecycle now
        }
        let cancelled = matches!(outcome, Some(JobOutcome::Cancelled));
        // Leg 1: Queued → Pausing / Cancelling.
        let interim = if cancelled {
            JobState::Cancelling
        } else {
            JobState::Pausing
        };
        record.state = interim;
        self.inner
            .events
            .publish(Arc::new(TransferEvent::StateChanged {
                job_id,
                from: JobState::Queued,
                to: interim,
            }));
        // Leg 2: settle.
        let settled_state = if cancelled {
            JobState::Done
        } else {
            JobState::Paused
        };
        record.state = settled_state;
        if let Some(outcome) = outcome {
            record.outcome = Some(outcome);
        }
        self.inner
            .events
            .publish(Arc::new(TransferEvent::StateChanged {
                job_id,
                from: interim,
                to: settled_state,
            }));
        Some(())
    }

    /// Attach: snapshot-on-attach + the live tail.
    pub fn subscribe(
        &self,
    ) -> (
        Vec<JobSnapshot>,
        tokio::sync::broadcast::Receiver<Arc<TransferEvent>>,
    ) {
        (self.snapshots(), self.inner.events.subscribe())
    }

    pub fn snapshot(&self, job_id: JobId) -> Option<JobSnapshot> {
        let jobs = self.inner.jobs.lock().expect("engine: jobs lock");
        jobs.get(&job_id).map(|r| snapshot(r, job_id))
    }

    pub fn snapshots(&self) -> Vec<JobSnapshot> {
        let jobs = self.inner.jobs.lock().expect("engine: jobs lock");
        let mut all: Vec<_> = jobs.iter().map(|(&id, r)| (id, snapshot(r, id))).collect();
        all.sort_by_key(|(id, _)| *id);
        all.into_iter().map(|(_, s)| s).collect()
    }

    /// Wait for `Done`/`Failed` (the task stops acting on its own in both).
    /// Test/supervisor helper — bounds itself, never hangs silently.
    pub async fn settled(&self, job_id: JobId) -> JobSnapshot {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
        let mut snap = self
            .snapshot(job_id)
            .unwrap_or_else(|| panic!("engine: settled() on unknown job {job_id}"));
        while !snap.state.is_settled() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "engine: job {job_id} never settled (state {:?})",
                snap.state
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
            snap = self.snapshot(job_id).expect("engine: record vanished");
        }
        snap
    }

    fn request_state(&self, job_id: JobId, to: JobState) -> Option<()> {
        let mut jobs = self.inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs.get_mut(&job_id)?;
        let from = record.state;
        if !from.can_transition_to(to) {
            return None;
        }
        record.state = to;
        self.inner
            .events
            .publish(Arc::new(TransferEvent::StateChanged { job_id, from, to }));
        Some(())
    }
}

fn snapshot(record: &JobRecord, id: JobId) -> JobSnapshot {
    JobSnapshot {
        id,
        kind: record.spec.kind(),
        connection_id: record.spec.connection_id(),
        name: record.spec.name().to_owned(),
        state: record.state,
        outcome: record.outcome.clone(),
        bytes_total: record.spec.bytes_total(),
        bytes_done: record.bytes_done,
        attempts: record.attempts,
    }
}

// ---------------------------------------------------------------- pump

/// Queue pump: claims every `Queued` job (flips to `Running`, publishes the
/// transition) and spawns its task; sleeps on notify between waves.
async fn pump_loop<E: TransferOpExecutor + 'static>(inner: Arc<EngineInner<E>>) {
    loop {
        for job_id in claim_queued(&inner) {
            tokio::spawn(run_job(inner.clone(), job_id));
        }
        inner.pump.notified().await;
    }
}

fn claim_queued<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>) -> Vec<JobId> {
    let mut claimed = Vec::new();
    let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
    let ids: Vec<JobId> = jobs
        .iter()
        .filter(|(_, r)| r.state == JobState::Queued)
        .map(|(id, _)| *id)
        .collect();
    for id in ids {
        let record = jobs
            .get_mut(&id)
            .expect("engine: record existed a line ago");
        record.state = JobState::Running;
        inner.events.publish(Arc::new(TransferEvent::StateChanged {
            job_id: id,
            from: JobState::Queued,
            to: JobState::Running,
        }));
        claimed.push(id);
    }
    claimed
}

// ------------------------------------------------------------ job task

/// One checkpoint evaluation at any pause point (before budget acquire and
/// between/at op boundaries). Never interrupts an in-flight op.
enum Gate {
    /// Proceed to the op attempt.
    Proceed,
    /// State settled to `Paused`; quit without touching outcomes.
    SettledPaused,
    /// Settle as `Done(Cancelled)` now.
    SettleCancelled,
    /// Someone else settled the job; quit silently.
    Quit,
}

fn checkpoint<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>, job_id: JobId) -> Gate {
    let state = {
        let jobs = inner.jobs.lock().expect("engine: jobs lock");
        jobs.get(&job_id).map(|r| r.state).unwrap_or(JobState::Done)
    };
    match state {
        JobState::Cancelling => Gate::SettleCancelled,
        JobState::Pausing => {
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            let record = jobs
                .get_mut(&job_id)
                .expect("engine: Pausing record existed");
            record.state = JobState::Paused;
            self_publish(inner, job_id, JobState::Pausing, JobState::Paused);
            Gate::SettledPaused
        }
        JobState::Paused | JobState::Done | JobState::Failed => Gate::Quit,
        // The pump claims Queued jobs before spawning tasks, so a task can
        // only ever see itself Running here.
        JobState::Running | JobState::Queued => Gate::Proceed,
    }
}

fn self_publish<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
    from: JobState,
    to: JobState,
) {
    inner
        .events
        .publish(Arc::new(TransferEvent::StateChanged { job_id, from, to }));
}

async fn run_job<E: TransferOpExecutor + 'static>(inner: Arc<EngineInner<E>>, job_id: JobId) {
    // Pre-budget checkpoint: cancel/pause may have arrived before the task
    // even got scheduled.
    match checkpoint(&inner, job_id) {
        Gate::Proceed => {}
        Gate::SettledPaused => return,
        Gate::SettleCancelled => {
            finish_cancelled(&inner, job_id);
            return;
        }
        Gate::Quit => return,
    }

    let spec: Option<JobSpec> = {
        let jobs = inner.jobs.lock().expect("engine: jobs lock");
        jobs.get(&job_id).map(|r| r.spec.clone())
    };
    let Some(spec) = spec else {
        return;
    };

    // Budget order: conn first, then global (budget.rs law). The permit
    // pair lives in this scope; the scope ends exactly when the task does.
    let _budget: BudgetPermit = inner.budgets.acquire(spec.connection_id()).await;

    loop {
        match checkpoint(&inner, job_id) {
            Gate::Proceed => {}
            Gate::SettledPaused => return,
            Gate::SettleCancelled => {
                finish_cancelled(&inner, job_id);
                return;
            }
            Gate::Quit => return,
        }

        let (op, prepared_sha1) = match load_op(&spec).await {
            Ok(op) => op,
            Err(err) => {
                // Prep failures (unreadable source) never reach the wire —
                // no attempt is counted: attempts == executor calls.
                settle_failed(&inner, job_id, error_text(&err));
                return;
            }
        };

        {
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            if let Some(record) = jobs.get_mut(&job_id) {
                record.attempts += 1;
            }
        }

        let reporter = progress_reporter(&inner, job_id);
        let executor = Arc::clone(&inner.executor);

        let result = executor.execute(op, reporter).await;
        match result {
            Ok(receipt) => {
                // Post-Ok gate is evaluated ONCE: cancel wins over pause,
                // pause settles Paused and DISCARDS the receipt (resume
                // re-issues the op — the documented small-upload law — so
                // verifying a receipt that is thrown away buys nothing).
                // Cancel still lands before pause when both are pending.
                match checkpoint(&inner, job_id) {
                    Gate::SettleCancelled => {
                        // The transfer may exist on B2 (best-effort cancel
                        // per plan §9 — slice-3 multipart gets the
                        // server-sided b2_cancel_large_file). Settle
                        // Cancelled either way.
                        finish_cancelled(&inner, job_id);
                        return;
                    }
                    Gate::SettledPaused => return,
                    Gate::Quit => return,
                    Gate::Proceed => {}
                }
                if let Err(failure) = verify_integrity(&spec, &receipt, prepared_sha1.as_deref()) {
                    settle_failed(&inner, job_id, failure);
                    return;
                }
                // Persist AFTER integrity passes — corrupt bytes never reach
                // the destination. A failed write fails loud (local storage
                // is not a wire problem and is not retried).
                if let (
                    JobSpec::Download {
                        destination: Some(path),
                        ..
                    },
                    OpReceipt::Downloaded { payload, .. },
                ) = (&spec, &receipt)
                    && let Err(e) = tokio::fs::write(path, payload.as_slice()).await
                {
                    settle_failed(
                        &inner,
                        job_id,
                        format!("persisting download to {path:?}: {e}"),
                    );
                    return;
                }
                record_progress(&inner, job_id, receipt.bytes_done());
                settle_completed(&inner, job_id);
                return;
            }
            Err(err) => {
                let attempts = {
                    let jobs = inner.jobs.lock().expect("engine: jobs lock");
                    jobs.get(&job_id).map(|r| r.attempts).unwrap_or(0)
                };
                match inner.retry.delay_for(attempts, &err) {
                    Some(delay) => {
                        inner
                            .events
                            .publish(Arc::new(TransferEvent::RetryScheduled {
                                job_id,
                                attempt: attempts,
                                delay_ms: u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                                reason: retry_reason(&err),
                            }));
                        tokio::time::sleep(delay).await;
                        // loop top → checkpoint re-evaluates; a pause/cancel
                        // during the sleep settles there and the failed
                        // attempt stays un-retried (state law wins).
                    }
                    None => {
                        settle_failed(&inner, job_id, error_text(&err));
                        return;
                    }
                }
            }
        }
    }
}

/// Prep an op from a spec. Disk IO happens HERE — the engine's job (b2-client
/// never touches the filesystem): file-backed uploads are read at attempt
/// time so retries send the file as it exists NOW. Errors are non-retryable
/// app-side facts (missing/unreadable file) dressed as `InvalidResponse`,
/// which the retry taxonomy maps to fail-loud-after-this-attempt.
///
/// For uploads the SECOND value is the sha1 of the prepared payload — the
/// integrity baseline for the bytes actually handed over. `expected_sha1`
/// (spec-level) wins when present; this is the fallback for file sources.
async fn load_op(spec: &JobSpec) -> Result<(TransferOp, Option<String>), ConnectionError> {
    match spec {
        JobSpec::Upload {
            connection_id,
            bucket_id,
            file_name,
            content_type,
            source,
            ..
        } => {
            let payload = match source {
                PayloadSource::Memory(bytes) => Arc::clone(bytes),
                PayloadSource::File(path) => {
                    let bytes = tokio::fs::read(path).await.map_err(|e| {
                        ConnectionError::InvalidResponse {
                            what: format!("reading upload source {path:?}: {e}"),
                        }
                    })?;
                    Arc::new(bytes)
                }
            };
            let prepared_sha1 = sha1_hex(&payload);
            Ok((
                TransferOp::UploadSmall {
                    connection_id: *connection_id,
                    bucket_id: bucket_id.clone(),
                    file_name: file_name.clone(),
                    content_type: content_type.clone(),
                    payload,
                },
                Some(prepared_sha1),
            ))
        }
        JobSpec::Download {
            connection_id,
            file_id,
            file_name,
            ..
        } => Ok((
            TransferOp::DownloadFile {
                connection_id: *connection_id,
                file_id: file_id.clone(),
                file_name: file_name.clone(),
            },
            None,
        )),
    }
}

fn progress_reporter<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> ProgressReporter {
    let inner = Arc::clone(inner);
    ProgressReporter::new(Arc::new(move |bytes_done: u64| {
        {
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            if let Some(record) = jobs.get_mut(&job_id) {
                record.bytes_done = bytes_done;
            }
        }
        let bytes_total = {
            let jobs = inner.jobs.lock().expect("engine: jobs lock");
            jobs.get(&job_id).map(|r| r.spec.bytes_total()).unwrap_or(0)
        };
        inner.events.publish(Arc::new(TransferEvent::Progress {
            job_id,
            bytes_done,
            bytes_total,
        }));
    }))
}

// ------------------------------------------------------------- settling

fn settle_completed<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>, job_id: JobId) {
    let outcome = JobOutcome::Completed;
    {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs
            .get_mut(&job_id)
            .expect("engine: completing record exists");
        let from = record.state;
        assert!(
            from.can_transition_to(JobState::Done),
            "engine: Completed-from-{from:?} is illegal for job {job_id}"
        );
        record.state = JobState::Done;
        record.outcome = Some(outcome.clone());
        self_publish(inner, job_id, from, JobState::Done);
    }
    inner
        .events
        .publish(Arc::new(TransferEvent::Completed { job_id, outcome }));
}

fn finish_cancelled<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>, job_id: JobId) {
    let outcome = JobOutcome::Cancelled;
    {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs
            .get_mut(&job_id)
            .expect("engine: cancelling record exists");
        assert!(
            record.state == JobState::Cancelling,
            "engine: finish_cancelled on state {:?} for job {job_id}",
            record.state
        );
        record.state = JobState::Done;
        record.outcome = Some(outcome.clone());
    }
    self_publish(inner, job_id, JobState::Cancelling, JobState::Done);
    inner
        .events
        .publish(Arc::new(TransferEvent::Completed { job_id, outcome }));
}

fn settle_failed<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>, job_id: JobId, error: String) {
    let outcome = JobOutcome::Failed(error.clone());
    {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs
            .get_mut(&job_id)
            .expect("engine: failing record exists");
        let from = record.state;
        assert!(
            from.can_transition_to(JobState::Failed),
            "engine: Failed-from-{from:?} is illegal for job {job_id}"
        );
        record.state = JobState::Failed;
        record.outcome = Some(outcome.clone());
        self_publish(inner, job_id, from, JobState::Failed);
    }
    inner
        .events
        .publish(Arc::new(TransferEvent::Failed { job_id, error }));
}

fn record_progress<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
    bytes_done: u64,
) {
    {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        if let Some(record) = jobs.get_mut(&job_id) {
            record.bytes_done = bytes_done;
        }
    }
    let bytes_total = {
        let jobs = inner.jobs.lock().expect("engine: jobs lock");
        jobs.get(&job_id).map(|r| r.spec.bytes_total()).unwrap_or(0)
    };
    inner.events.publish(Arc::new(TransferEvent::Progress {
        job_id,
        bytes_done,
        bytes_total,
    }));
}

// ------------------------------------------------------------ integrity

fn sha1_hex(data: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// T004 integrity law: verify on completion, fail loud — never accept a
/// receipt whose digest disagrees with the bytes we hold.
fn verify_integrity(
    spec: &JobSpec,
    receipt: &OpReceipt,
    prepared_sha1: Option<&str>,
) -> Result<(), String> {
    match (spec, receipt) {
        (
            JobSpec::Upload {
                expected_sha1,
                file_name,
                ..
            },
            OpReceipt::Uploaded {
                sha1: receipt_sha1, ..
            },
        ) => {
            // expected_sha1 is the caller's claim; prepared_sha1 is the
            // engine's own digest of the bytes it actually sent. Either
            // order — the acknowledged sha1 must match the sent bytes.
            let expected = expected_sha1
                .clone()
                .or_else(|| prepared_sha1.map(str::to_owned))
                .ok_or_else(|| {
                    format!("integrity: upload {file_name} has no sha1 baseline (no expected, none prepared)")
                })?;
            if receipt_sha1 != &expected {
                return Err(format!(
                    "integrity: upload receipt sha1 {receipt_sha1} != expected {expected}"
                ));
            }
            Ok(())
        }
        (
            JobSpec::Download {
                expected_sha1,
                file_name,
                ..
            },
            OpReceipt::Downloaded {
                payload,
                sha1: receipt_sha1,
            },
        ) => {
            let received = sha1_hex(payload);
            if received != *expected_sha1 {
                return Err(format!(
                    "integrity: download {file_name} received sha1 {received} != expected {expected_sha1}"
                ));
            }
            if receipt_sha1 != expected_sha1 {
                return Err(format!(
                    "integrity: download {file_name} transport-reported sha1 {receipt_sha1} != expected {expected_sha1}"
                ));
            }
            Ok(())
        }
        (JobSpec::Upload { .. }, OpReceipt::Cancelled { .. })
        | (JobSpec::Download { .. }, OpReceipt::Cancelled { .. }) => Err(format!(
            "integrity: transport returned {receipt:?} for a {:?} job — wire-contract violation",
            spec.kind()
        )),
        (spec, receipt) => Err(format!(
            "integrity: receipt kind {receipt:?} cannot settle a {:?} job",
            spec.kind()
        )),
    }
}

fn retry_reason(err: &ConnectionError) -> String {
    match err {
        ConnectionError::Transport { message } => format!("transport: {message}"),
        ConnectionError::B2 { status, code, .. } => format!("status {status} ({code})"),
        ConnectionError::InvalidResponse { what } => format!("invalid response: {what}"),
    }
}

/// Full error text for the failure outcome (no `Display` on the taxonomy —
/// structured errors stay structured at the API surface).
fn error_text(err: &ConnectionError) -> String {
    match err {
        ConnectionError::Transport { message } => format!("transport: {message}"),
        ConnectionError::B2 {
            status,
            code,
            message,
            ..
        } => format!("status {status} ({code}): {message}"),
        ConnectionError::InvalidResponse { what } => format!("invalid response: {what}"),
    }
}
