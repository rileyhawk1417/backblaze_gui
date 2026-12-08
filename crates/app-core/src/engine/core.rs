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
use std::io::SeekFrom;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha1::{Digest, Sha1};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::Notify;

use crate::ConnectionError;

use super::budget::{BudgetPermit, Budgets};
use super::checkpoint::{CheckpointSink, NoopCheckpoints, ledger_row_of, payload_of};
use super::events::{EventBus, TransferEvent};
use super::executor::{OpReceipt, ProgressReporter, TransferOp, TransferOpExecutor};
use super::history::{NoopHistory, TransferHistory, summary_of};
use super::job::{ConnectionId, JobId, JobOutcome, JobSnapshot, JobSpec, JobState, PayloadSource};
use super::recovery::{
    RecoveryOutcome, RecoveryReconcile, reconcile_pending, recover as recover_unfinished,
};
use super::retry::RetryPolicy;

/// Cheap shared control surface. State reads (`snapshot`, `subscribe`, …)
/// are sync — they lock briefly, never await. `start()` must run inside a
/// tokio context (facade runtime, tests, or a headless `#[tokio::main]`);
/// the engine spawns on the caller's runtime, never a runtime of its own
/// (connection.rs law 1 — one runtime per process once reqwest enters play
/// in slice 2).
pub struct EngineHandle<E: TransferOpExecutor + 'static> {
    /// The single shared-control surface (`pub(super)` so sibling modules —
    /// recovery.rs, the T011 sink wiring — reuse one inner without extra
    /// plumbing).
    pub(super) inner: Arc<EngineInner<E>>,
}

/// Cheap handle clone — the Arc is all there is. Hand-implemented so the
/// bound stays on the executor trait, not on `E: Clone` (a derive would
/// wrongly demand the executor be clonable).
impl<E: TransferOpExecutor> Clone for EngineHandle<E> {
    fn clone(&self) -> Self {
        EngineHandle {
            inner: Arc::clone(&self.inner),
        }
    }
}

pub(super) struct EngineInner<E: TransferOpExecutor> {
    pub(super) executor: Arc<E>,
    pub(super) budgets: Budgets,
    pub(super) events: EventBus,
    pub(super) retry: RetryPolicy,
    pub(super) jobs: Mutex<HashMap<JobId, JobRecord>>,
    pub(super) seq: AtomicU64,
    /// Wake signal for the queue pump.
    pub(super) pump: Notify,
    /// Settled-job history sink (slice 4). Calls happen OUTSIDE the jobs
    /// lock after settlement publishes — advisory only, never a state
    /// carrier (see history.rs laws).
    pub(super) history: Arc<dyn TransferHistory>,
    /// Durable-checkpoint sink (T011). Same calling discipline as
    /// `history`: outside the jobs lock; a persist failure never blocks a
    /// settle (initial-persist failure fails the job loud pre-op;
    /// incremental failures are retried at the next part boundary).
    pub(super) checkpoints: Arc<dyn CheckpointSink>,
    /// Recovery-collected reconcile targets (T011 slice 2). Empty until a
    /// recovery scan parked seeds; consumed bucket-by-bucket at the attach-
    /// kicked sweep, where a live session exists to list and cancel.
    pub(super) recovery_reconcile: Mutex<RecoveryReconcile>,
}

pub(super) struct JobRecord {
    pub(super) spec: JobSpec,
    pub(super) state: JobState,
    pub(super) outcome: Option<JobOutcome>,
    pub(super) bytes_done: u64,
    /// Total execute() calls for this job (original attempt + replays).
    /// Cleanup ops (best-effort server-side cancel for large jobs) are NOT
    /// attempts — they are not transfer work.
    pub(super) attempts: u32,
    /// Multipart progress (`UploadLarge` only): the started file id, the
    /// completed part receipts (part number + server-acknowledged sha1, in
    /// plan order), and the finish flag. Absorbed BEFORE the post-Ok
    /// checkpoint so pause/resume keeps completed parts (T011 hook).
    pub(super) large: Option<LargeJobProgress>,
    /// Server-side copy/move stage (`CopyMove` only): whether the copy
    /// receipt was absorbed — the delete leg only stages after it. Recovery
    /// always restarts at the copy (re-copying accumulates one extra
    /// version — the benign direction per the D5 law).
    pub(super) copy_move: Option<CopyMoveProgress>,
    /// Permanent-delete progress (`DeleteVersions` only): the absorbed
    /// target ids from the FROZEN plan. Unlike CopyMove (restart-at-copy,
    /// where re-copying is the benign direction) a re-delete is NOT
    /// idempotent-safe — the shell records every absorbed id and the
    /// loader resumes at the FIRST non-absorbed target. Never rolled
    /// back, never re-walked (a fresh walk could see versions the frozen
    /// plan lacks — a silent half-delete).
    pub(super) delete_versions: Option<DeleteVersionsProgress>,
    /// A task owns this job's lifecycle — either the run_job task (pump
    /// claim) or a settle-cancelled cleanup task (cancelling a paused job).
    /// Cancelled jobs with `owned == false` (paused-then-cancelled) are
    /// claimed by the pump, which spawns the cleanup (large jobs get a
    /// best-effort server-side `b2_cancel_large_file`) — nothing else would
    /// ever settle them (slice-3 law). The flag is also the claim marker:
    /// one claim, one cleanup.
    pub(super) owned: bool,
    /// Leg W boot repair only: the settled history row's `total_bytes`, set
    /// when adopting a settled child whose spec carries no expected bytes
    /// (0 = derive from the spec). The snapshot render reads it first.
    pub(super) bytes_total_override: u64,
}

/// Multipart progress for one `UploadLarge` job.
#[derive(Debug, Clone, Default)]
pub struct LargeJobProgress {
    /// Set once `b2_start_large_file` is absorbed (the wire object exists).
    pub file_id: Option<String>,
    /// (part_number, server-acknowledged sha1) in plan order — strictly
    /// appended, out-of-order receipts are integrity violations.
    pub completed: Vec<(u32, String)>,
    /// Set once the finish receipt is absorbed — the job is done wire-side.
    pub finished: bool,
}

/// Server-side copy/move stage for one `CopyMove` job.
#[derive(Debug, Clone, Default)]
pub struct CopyMoveProgress {
    /// Set once the copy receipt is absorbed — the delete leg (moves) only
    /// stages after this.
    pub copied: bool,
    /// Set once the delete receipt is absorbed — with `copied` this is what
    /// lets the op stream report exhausted (`Ok(None)`). Without it a move
    /// would re-stage the delete forever.
    pub deleted: bool,
}

/// Permanent-delete progress for one `DeleteVersions` job (T017 slice 3):
/// the absorbed target ids, in absorb order (plan order guaranteed by the
/// receipt-order law in `absorb_receipt`). The recovery shell persists
/// this list after every absorb — a crash resumes at the first target
/// whose id is NOT here.
#[derive(Debug, Clone, Default)]
pub struct DeleteVersionsProgress {
    pub deleted: Vec<String>,
}

impl<E: TransferOpExecutor + 'static> EngineHandle<E> {
    /// Start the engine on the current tokio context. History defaults to
    /// the no-op sink — hostless/test engines stay DB-free by default.
    pub fn start(
        executor: E,
        budgets: Budgets,
        retry: RetryPolicy,
        event_capacity: usize,
    ) -> EngineHandle<E> {
        Self::start_with_history(
            executor,
            budgets,
            retry,
            event_capacity,
            Arc::new(NoopHistory),
        )
    }

    /// Start with an explicit history sink (the app singleton wires
    /// [`history::DbHistory`]).
    pub fn start_with_history(
        executor: E,
        budgets: Budgets,
        retry: RetryPolicy,
        event_capacity: usize,
        history: Arc<dyn TransferHistory>,
    ) -> EngineHandle<E> {
        Self::start_durable(
            executor,
            budgets,
            retry,
            event_capacity,
            history,
            Arc::new(NoopCheckpoints),
        )
    }

    /// Start with durability wired (T011): every job persists its ledger
    /// row + checkpoint shell through `checkpoints` before the first op and
    /// after every multipart absorb. Settles clear both rows through the
    /// same sink. A non-recovering engine (hostless tests) keeps
    /// [`NoopCheckpoints`].
    pub fn start_durable(
        executor: E,
        budgets: Budgets,
        retry: RetryPolicy,
        event_capacity: usize,
        history: Arc<dyn TransferHistory>,
        checkpoints: Arc<dyn CheckpointSink>,
    ) -> EngineHandle<E> {
        let inner = Arc::new(EngineInner {
            executor: Arc::new(executor),
            budgets,
            events: EventBus::new(event_capacity),
            retry,
            jobs: Mutex::new(HashMap::new()),
            seq: AtomicU64::new(0),
            pump: Notify::new(),
            history,
            checkpoints,
            recovery_reconcile: Mutex::new(RecoveryReconcile::default()),
        });
        let handle = EngineHandle { inner };
        let pump_inner: Arc<EngineInner<E>> = handle.inner.clone();
        tokio::spawn(pump_loop(pump_inner));
        handle
    }

    /// Recover durable unfinished work through the sink (T011 startup scan):
    /// a fresh engine, then the ledger rebuilt as Paused jobs (resumable)
    /// and interrupted ones (settled failed loud). Enqueue ids mint above
    /// the recovery ceiling. `start_durable` never scans.
    pub fn recover_durable(
        executor: E,
        budgets: Budgets,
        retry: RetryPolicy,
        event_capacity: usize,
        history: Arc<dyn TransferHistory>,
        checkpoints: Arc<dyn CheckpointSink>,
    ) -> (EngineHandle<E>, Vec<RecoveryOutcome>) {
        let handle = Self::start_durable(
            executor,
            budgets,
            retry,
            event_capacity,
            history,
            Arc::clone(&checkpoints),
        );
        let outcomes = recover_unfinished(&handle, checkpoints);
        (handle, outcomes)
    }

    /// T011 slice 2 — sweep the recovery scan's pending reconcile targets
    /// through the connection this id resolves to. Kick at `attach_session`
    /// (a live session is the only way to list a bucket); safe to call any
    /// number of times — raced runs pop distinct targets, and an empty
    /// pending set returns immediately.
    pub async fn recovery_reconcile(&self, connection_id: ConnectionId) {
        reconcile_pending(&self.inner, connection_id).await;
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
        // UploadLarge/CopyLarge jobs reveal their exact plan total
        // immediately — the first thing a percent bar can be drawn against.
        // Small jobs keep their claim-time zero reveal (claim_queued's `if
        // small` gate).
        let large_total = match &spec {
            JobSpec::UploadLarge { .. } | JobSpec::CopyLarge { .. } => Some(spec.bytes_total()),
            _ => None,
        };
        {
            let mut jobs = self.inner.jobs.lock().expect("engine: jobs lock");
            jobs.insert(
                id,
                JobRecord {
                    large: matches!(
                        spec,
                        JobSpec::UploadLarge { .. } | JobSpec::CopyLarge { .. }
                    )
                    .then(LargeJobProgress::default),
                    // Trash jobs ride BOTH records: the copy flag gates
                    // the deletes, the delete shell freezes the plan.
                    copy_move: matches!(
                        spec,
                        JobSpec::CopyMove { .. }
                            | JobSpec::CopyLarge { .. }
                            | JobSpec::TrashMove { .. }
                    )
                    .then(CopyMoveProgress::default),
                    delete_versions: matches!(
                        spec,
                        JobSpec::DeleteVersions { .. } | JobSpec::TrashMove { .. }
                    )
                    .then(DeleteVersionsProgress::default),
                    spec,
                    state: JobState::Queued,
                    outcome: None,
                    bytes_done: 0,
                    attempts: 0,
                    owned: false,
                    bytes_total_override: 0,
                },
            );
        }
        self.inner.events.publish(Arc::new(TransferEvent::Queued {
            job_id: id,
            connection_id,
            name,
            kind,
        }));
        if let Some(bytes_total) = large_total {
            self.inner.events.publish(Arc::new(TransferEvent::Progress {
                job_id: id,
                bytes_done: 0,
                bytes_total,
            }));
        }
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
    ///
    /// Cancelled jobs WITH a live task settle from that task's next
    /// checkpoint. Cancelled jobs without one (paused-then-cancelled) are
    /// claimed by the pump, which spawns the cleanup task (large jobs get
    /// a best-effort server-side `b2_cancel_large_file`) — hence the pump
    /// wake-up below.
    pub fn cancel(&self, job_id: JobId) -> bool {
        if self
            .stop_queued_job(job_id, Some(JobOutcome::Cancelled))
            .is_some()
        {
            return true;
        }
        if self.request_state(job_id, JobState::Cancelling).is_some() {
            // The pump must hear about task-less cancelling jobs; for a
            // live task the wake-up is at worst one harmless spin.
            self.inner.pump.notify_one();
            return true;
        }
        false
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
        // A queued-cancel settles Done — history row. A queued-pause stays
        // resumable: no row until it finally lands somewhere.
        if cancelled {
            let summary = summary_of(
                &record.spec,
                job_id,
                record.outcome.as_ref().expect("cancelled outcome just set"),
                record.bytes_done,
            );
            drop(jobs);
            self.inner.history.record(&summary);
            // T011 settled-clear law (queued-cancel: nothing was persisted
            // for an unclaimed job, so this is a no-op defensive clear).
            self.inner.checkpoints.clear(job_id);
        }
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

    /// Adopt a SETTLED child as an in-memory settled record (Leg W boot
    /// repair): the ledger holds no settled jobs, but the batch registry
    /// persists each child's originating spec and the history row holds
    /// the outcome. Boot must rebuild the settled view from that truth —
    /// otherwise `batch_child_snapshots` silently shrinks to just the
    /// rehydrated in-flight children (the registry row intact, the view a
    /// lie). A live record is never stomped (`or_insert_with`).
    /// `bytes_hint` is the history row's `total_bytes` — a spec without
    /// expected bytes totals zero, and history is the settled truth.
    pub(crate) fn adopt_settled(
        &self,
        job_id: JobId,
        spec: JobSpec,
        outcome: JobOutcome,
        bytes_hint: u64,
    ) {
        let state = match &outcome {
            JobOutcome::Completed | JobOutcome::Cancelled => JobState::Done,
            JobOutcome::Failed(_) => JobState::Failed,
        };
        let spec_bytes = spec.bytes_total().max(bytes_hint);
        let bytes_done = match &outcome {
            JobOutcome::Completed | JobOutcome::Cancelled => spec_bytes,
            JobOutcome::Failed(_) => 0,
        };
        let mut jobs = self.inner.jobs.lock().expect("engine: jobs lock");
        jobs.entry(job_id).or_insert_with(|| JobRecord {
            // Same per-kind record inits as enqueue — inert on settled jobs.
            large: matches!(
                spec,
                JobSpec::UploadLarge { .. } | JobSpec::CopyLarge { .. }
            )
            .then(LargeJobProgress::default),
            copy_move: matches!(
                spec,
                JobSpec::CopyMove { .. } | JobSpec::CopyLarge { .. } | JobSpec::TrashMove { .. }
            )
            .then(CopyMoveProgress::default),
            delete_versions: matches!(
                spec,
                JobSpec::DeleteVersions { .. } | JobSpec::TrashMove { .. }
            )
            .then(DeleteVersionsProgress::default),
            spec,
            state,
            outcome: Some(outcome),
            bytes_done,
            attempts: 1,
            owned: false,
            bytes_total_override: spec_bytes,
        });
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
    let bytes_total = if record.bytes_total_override > 0 {
        record.bytes_total_override
    } else {
        record.spec.bytes_total()
    };
    JobSnapshot {
        id,
        kind: record.spec.kind(),
        connection_id: record.spec.connection_id(),
        name: record.spec.name().to_owned(),
        state: record.state,
        outcome: record.outcome.clone(),
        bytes_total,
        bytes_done: record.bytes_done,
        attempts: record.attempts,
    }
}

// ---------------------------------------------------------------- pump

/// Queue pump: claims every `Queued` job (flips to `Running`, publishes the
/// transition) and spawns its task; claims every task-less `Cancelling` job
/// (paused-then-cancelled) and spawns its cleanup task. Sleeps on notify
/// between waves.
async fn pump_loop<E: TransferOpExecutor + 'static>(inner: Arc<EngineInner<E>>) {
    loop {
        for job_id in claim_queued(&inner) {
            tokio::spawn(run_job(inner.clone(), job_id));
        }
        for job_id in claim_taskless_cancellations(&inner) {
            tokio::spawn(settle_cancelled_with_cleanup(inner.clone(), job_id));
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
        record.owned = true;
        // Re-entry law: a small job that re-enters the queue (resume or
        // requeue) has already absorbed its full byte total on an earlier
        // op — carrying `bytes_done == total` into the re-run is what made
        // the UI read "58.7 MiB of 58.7 MiB" while the job was still
        // working. Clear it at claim and publish a fresh zero Progress so
        // attached surfaces reset to 0% for the re-run. `attempts` is
        // intentionally untouched: dispatches stay monotonic
        // (`tests.rs` pins `attempts == 2` on both re-entry paths).
        // Multipart jobs are exempt: absorbed part bytes are the T011
        // resume hook — a re-claimed large job continues at the NEXT part
        // and its cumulative total must survive the claim.
        let small = record.large.is_none();
        if small {
            record.bytes_done = 0;
        }
        inner.events.publish(Arc::new(TransferEvent::StateChanged {
            job_id: id,
            from: JobState::Queued,
            to: JobState::Running,
        }));
        if small {
            let bytes_total = record.spec.bytes_total();
            inner.events.publish(Arc::new(TransferEvent::Progress {
                job_id: id,
                bytes_done: 0,
                bytes_total,
            }));
        }
        claimed.push(id);
    }
    claimed
}

/// Claim `Cancelling` jobs whose lifecycle task is gone (paused-then-
/// cancelled — `owned` was cleared when the job settled Paused). Jobs with
/// a live task are NOT claimed: that task handles the settle at its next
/// checkpoint, and a duplicate cleanup would race it (harmless thanks to
/// idempotent settlement, but wasteful and confusing in op traces).
fn claim_taskless_cancellations<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>) -> Vec<JobId> {
    let mut claimed = Vec::new();
    {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let ids: Vec<JobId> = jobs
            .iter()
            .filter(|(_, r)| r.state == JobState::Cancelling && !r.owned)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            // The cleanup owns the settle now — claimed exactly once.
            let record = jobs
                .get_mut(&id)
                .expect("engine: record existed a line ago");
            record.owned = true;
            claimed.push(id);
        }
    }
    // No state flip: the settle transition (Cancelling → Done) belongs to
    // the cleanup, and `finish_cancelled` is idempotent if a racer shows up.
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
            // The task is about to return — the job becomes task-less;
            // a later cancel gets claimed by the pump (cleanup path).
            record.owned = false;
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
            settle_cancelled_with_cleanup(inner.clone(), job_id).await;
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

    // T011 persistence law: ledger row + initial shell land HERE, before
    // the budget is even acquired — a process death while queued/budget-
    // parked still leaves a resumable ledger row. Initial-persist failure
    // settles the job failed loud: nothing has mutated server-side yet,
    // and an unpersisted job cannot guarantee resumability.
    if let Err(reason) = persist_checkpoint(&inner, job_id) {
        settle_failed_with_cleanup(inner.clone(), job_id, reason).await;
        return;
    }

    // Budget order: conn first, then global (budget.rs law). The permit
    // pair lives in this scope; the scope ends exactly when the task does.
    let _budget: BudgetPermit = inner.budgets.acquire(spec.connection_id()).await;

    loop {
        match checkpoint(&inner, job_id) {
            Gate::Proceed => {}
            Gate::SettledPaused => return,
            Gate::SettleCancelled => {
                settle_cancelled_with_cleanup(inner.clone(), job_id).await;
                return;
            }
            Gate::Quit => return,
        }

        let large_now = large_progress_of(&inner, job_id);
        let copy_now = copy_stage_of(&inner, job_id);
        let delete_now = delete_stage_of(&inner, job_id);
        // A `None` load means the job's op stream is exhausted — every op
        // ran and was absorbed (multipart: the finish receipt is in). For
        // one-shot specs this is unreachable (they always stage exactly one
        // op; completion settles below instead).
        let (op, prepared_sha1) = match load_op(
            &spec,
            large_now.as_ref(),
            copy_now.as_ref(),
            delete_now.as_ref(),
        )
        .await
        {
            Ok(Some(next)) => next,
            Ok(None) => {
                // Exhausted stream — resync display bytes to the plan total.
                // CopyMove receipts may carry the server-side length even
                // when the spec had no `expected_bytes` (cache missed the
                // digest row) — take the max so an absorbed receipt is
                // never clobbered back to 0.
                let absorbed = copy_stage_of(&inner, job_id).map_or(0, |_| {
                    let jobs = inner.jobs.lock().expect("engine: jobs lock");
                    jobs.get(&job_id).map(|r| r.bytes_done).unwrap_or(0)
                });
                record_progress(&inner, job_id, spec.bytes_total().max(absorbed));
                settle_completed(&inner, job_id);
                return;
            }
            Err(err) => {
                // Prep failures (unreadable source) never reach the wire —
                // no attempt is counted: attempts == executor calls for
                // transfer ops.
                settle_failed_with_cleanup(inner.clone(), job_id, error_text(&err)).await;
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
                // 1) Verify BEFORE anything is absorbed — unverifiable
                //    receipts never enter job state (T004 law).
                if let Err(failure) = verify_integrity(&spec, &receipt, prepared_sha1.as_deref()) {
                    settle_failed_with_cleanup(inner.clone(), job_id, failure).await;
                    return;
                }
                // 2) Absorb the receipt into job state (multipart: file id,
                //    part digests, finish flag) + publish progress. Absorbed
                //    work survives pause/resume: a resumed multipart job
                //    continues at the NEXT part (T011 hook), never re-rolls
                //    completed parts.
                if let Err(failure) = absorb_receipt(&inner, job_id, &spec, &receipt) {
                    settle_failed_with_cleanup(inner.clone(), job_id, failure).await;
                    return;
                }
                // 2.5) T011: multipart absorb persists the shell
                // synchronously with the absorb (no await between them, so
                // the process cannot die between absorb and persist).
                // One-shot specs hold no incremental state. A failed write
                // is LOGGED and retried at the next part boundary by
                // overwriting the stale shell wholesale. CopyLarge rides
                // the same law: part receipts, the finish flag AND the
                // move-leg deleted flag are all absorb-time durable state
                // (a kill between a delete and its persist would re-issue
                // the delete — data-loss ordering).
                if matches!(
                    spec,
                    JobSpec::UploadLarge { .. }
                        | JobSpec::DeleteVersions { .. }
                        | JobSpec::CopyLarge { .. }
                        | JobSpec::TrashMove { .. }
                ) && let Err(reason) = persist_checkpoint(&inner, job_id)
                {
                    eprintln!(
                        "engine: incremental checkpoint persist failed for job {job_id} (retried at next part boundary): {reason}"
                    );
                }
                // 3) Persist AFTER integrity passes — corrupt bytes never
                //    reach the destination. A failed write fails loud (local
                //    storage is not a wire problem and is not retried).
                if let (
                    JobSpec::Download {
                        destination: Some(path),
                        ..
                    },
                    OpReceipt::Downloaded { payload, .. },
                ) = (&spec, &receipt)
                    && let Err(e) = tokio::fs::write(path, payload.as_slice()).await
                {
                    settle_failed_with_cleanup(
                        inner.clone(),
                        job_id,
                        format!("persisting download to {path:?}: {e}"),
                    )
                    .await;
                    return;
                }
                // 4) Post-Ok checkpoint, evaluated ONCE: cancel wins over
                //    pause, pause settles Paused and returns — the resumed
                //    (or requeued) task re-stages `load_op` and lands on the
                //    NEXT op (absorbed receipts are kept). The small-op law
                //    "resume re-issues the op" still holds: nothing was
                //    settled-Completed yet, so the resume re-runs the last
                //    op (small jobs re-upload/re-fetch; multipart jobs DO
                //    NOT re-run absorbed parts — absorbed state wins).
                match checkpoint(&inner, job_id) {
                    Gate::SettleCancelled => {
                        // The transfer may exist on B2 — large jobs clean up
                        // server-side (best-effort b2_cancel_large_file,
                        // plan §9); small uploads cannot be cancelled by any
                        // wire primitive, so settle regardless.
                        settle_cancelled_with_cleanup(inner.clone(), job_id).await;
                        return;
                    }
                    Gate::SettledPaused => return,
                    Gate::Quit => return,
                    Gate::Proceed => {}
                }
                // 5) One-shot specs (small upload, download) are complete
                //    right here; multipart AND CopyMove jobs loop until
                //    `load_op` says the stream is exhausted (multipart:
                //    every part + finish absorbed; CopyMove: the copy leg,
                //    then — for moves only — the delete leg staged after
                //    the copy receipt; a pure copy exhausts immediately).
                //    Settling a move at the copy would silently turn it
                //    into a copy — never deletes the source.
                if !matches!(
                    spec,
                    JobSpec::UploadLarge { .. }
                        | JobSpec::CopyLarge { .. }
                        | JobSpec::CopyMove { .. }
                        | JobSpec::DeleteVersions { .. }
                        | JobSpec::TrashMove { .. }
                ) {
                    settle_completed(&inner, job_id);
                    return;
                }
            }
            Err(err) => {
                // T017 slice-3 crash-window law: a `not_found` for a
                // DeleteVersions job's STAGED target means the version is
                // already gone server-side — the previous process deleted
                // it and died before its shell persist (or an external
                // delete raced the job). The goal state for that id
                // already holds: absorb it honestly and continue — NOT a
                // failure, NOT a retry. Every other error takes the normal
                // retry/fail path below.
                if matches!(
                    spec,
                    JobSpec::DeleteVersions { .. } | JobSpec::TrashMove { .. }
                ) && is_version_already_gone(&err)
                    && let Some(file_id) = staged_unabsorbed_target(&inner, job_id, &spec)
                {
                    let receipt = OpReceipt::Deleted { file_id };
                    if let Err(failure) = absorb_receipt(&inner, job_id, &spec, &receipt) {
                        settle_failed_with_cleanup(inner.clone(), job_id, failure).await;
                        return;
                    }
                    if let Err(reason) = persist_checkpoint(&inner, job_id) {
                        eprintln!(
                            "engine: incremental checkpoint persist failed for job {job_id}: {reason}"
                        );
                    }
                    continue;
                }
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
                        settle_failed_with_cleanup(inner.clone(), job_id, error_text(&err)).await;
                        return;
                    }
                }
            }
        }
    }
}

/// Prep an op from a spec + multipart progress. Disk IO happens HERE — the
/// engine's job (b2-client never touches the filesystem):
///
/// - file-backed uploads are read at attempt time so retries send the file
///   as it exists NOW; part slices are read at offset; the FINISH prep
///   re-reads the whole source and digests it (mutation law: per-part
///   digests cannot catch drift between part reads).
/// - Errors are non-retryable app-side facts (missing/unreadable file)
///   dressed as `InvalidResponse`, which the retry taxonomy maps to
///   fail-loud-after-this-attempt.
///
/// For uploads the SECOND value is the sha1 of the prepared payload — the
/// integrity baseline for the bytes actually handed over. `expected_sha1`
/// (spec-level) wins when present; this is the fallback for file sources.
///
/// Returns `Ok(None)` when the op stream is exhausted — multipart job, all
/// parts uploaded AND the finish receipt absorbed. One-shot specs always
/// stage exactly one op (their completion is settled by the caller).
async fn load_op(
    spec: &JobSpec,
    large: Option<&LargeJobProgress>,
    copy: Option<&CopyMoveProgress>,
    delete: Option<&DeleteVersionsProgress>,
) -> Result<Option<(TransferOp, Option<String>)>, ConnectionError> {
    // CopyMove stages its OWN copy progress through the loader — the
    // `copy_move` record flag is set at absorb time; the loader needs the
    // stage, so multipart-style progress is threaded for it too.
    match spec {
        JobSpec::Upload {
            connection_id,
            bucket_id,
            file_name,
            content_type,
            source,
            ..
        } => {
            let payload = read_source(source).await?;
            let prepared_sha1 = sha1_hex(&payload);
            Ok(Some((
                TransferOp::UploadSmall {
                    connection_id: *connection_id,
                    bucket_id: bucket_id.clone(),
                    file_name: file_name.clone(),
                    content_type: content_type.clone(),
                    payload,
                },
                Some(prepared_sha1),
            )))
        }
        JobSpec::CopyMove {
            connection_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            delete_source,
            ..
        } => {
            // Stage 1 — the destination copy does not exist yet. Stage 2 —
            // a move deletes the source version ONLY after the copy receipt
            // was absorbed (the copy, not cache hope, gates the delete).
            let (copied, deleted) = copy.map_or((false, false), |p| (p.copied, p.deleted));
            match (copied, deleted, *delete_source) {
                (false, _, _) => Ok(Some((
                    TransferOp::CopyFile {
                        connection_id: *connection_id,
                        source_file_id: source_file_id.clone(),
                        dest_file_name: dest_file_name.clone(),
                    },
                    None,
                ))),
                (true, false, true) => Ok(Some((
                    TransferOp::DeleteFile {
                        connection_id: *connection_id,
                        file_id: source_file_id.clone(),
                        file_name: source_file_name.clone(),
                    },
                    None,
                ))),
                // Copy absorbed + nothing left to stage (pure copy), or the
                // delete absorbed too (move complete) — stream exhausted.
                (true, _, false) | (true, true, _) => Ok(None),
                // (false, true, _) — delete staged without a copy — cannot
                // occur: the absorb guard rejects a Deleted receipt for a
                // job whose copy never absorbed, loud.
            }
        }
        JobSpec::TrashMove {
            connection_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            targets,
            ..
        } => {
            // Leg 1 — the trash copy. Restart-at-copy law (CopyMove's):
            // a recovered job re-copies (one extra trash version, benign).
            let copied = copy.is_some_and(|p| p.copied);
            if !copied {
                return Ok(Some((
                    TransferOp::CopyFile {
                        connection_id: *connection_id,
                        source_file_id: source_file_id.clone(),
                        dest_file_name: dest_file_name.clone(),
                    },
                    None,
                )));
            }
            // Leg 2+ — delete the original stack, one wire call per
            // non-absorbed target, STRICTLY in the frozen plan order
            // (DeleteVersions law; the head is a target too — the marker
            // rows ride along). The copy receipt gates every delete.
            // Empty plan: an enqueue bug — the surface refuses empty
            // walks, so fail loud.
            if targets.is_empty() {
                return Err(ConnectionError::InvalidResponse {
                    what: "trash job has an empty delete plan (enqueue bug)".into(),
                });
            }
            let progress = delete.ok_or_else(|| ConnectionError::InvalidResponse {
                what: "trash job has no delete progress record (enqueue bug)".into(),
            })?;
            match targets
                .iter()
                .position(|t| !progress.deleted.iter().any(|id| id == &t.file_id))
            {
                Some(index) => Ok(Some((
                    TransferOp::DeleteFile {
                        connection_id: *connection_id,
                        file_id: targets[index].file_id.clone(),
                        file_name: source_file_name.clone(),
                    },
                    None,
                ))),
                // Copy absorbed + the whole stack deleted: exhausted.
                None => Ok(None),
            }
        }
        JobSpec::CopyLarge {
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            content_type,
            delete_source,
            plan,
            ..
        } => {
            let large = large.ok_or_else(|| ConnectionError::InvalidResponse {
                what: "multipart job has no progress record (enqueue bug)".into(),
            })?;
            // The delete-leg flag rides the CopyMoveProgress container
            // (set at absorb time); the copy machinery itself lives in the
            // multipart ledger. Delete gates on the FINISH receipt — a
            // delete before the destination is assembled is a data-loss
            // ordering and must never stage.
            let deleted = copy.map(|p| p.deleted).unwrap_or(false);
            // Stage 1 — the destination large file does not exist yet.
            let Some(file_id) = &large.file_id else {
                return Ok(Some((
                    TransferOp::StartLargeFile {
                        connection_id: *connection_id,
                        bucket_id: bucket_id.clone(),
                        file_name: dest_file_name.clone(),
                        content_type: content_type.clone(),
                    },
                    None,
                )));
            };
            if large.finished {
                if *delete_source && !deleted {
                    // Stage 3b — the move's delete leg, LAST. The gate pair
                    // mirrors the CopyMove loader (absorbed copy → delete).
                    return Ok(Some((
                        TransferOp::DeleteFile {
                            connection_id: *connection_id,
                            file_id: source_file_id.clone(),
                            file_name: source_file_name.clone(),
                        },
                        None,
                    )));
                }
                // Stage 4 — finish absorbed (+ delete leg done or n/a):
                // stream exhausted.
                return Ok(None);
            }
            // Stage 2 — first slice not yet absorbed, strictly in plan
            // order. NO file IO and NO digests: server-side part copies
            // carry no engine bytes, so there is nothing to prepare — the
            // server verifies and echoes each part.
            match plan
                .iter()
                .find(|s| !large.completed.iter().any(|(n, _)| *n == s.number))
            {
                Some(slice) => Ok(Some((
                    TransferOp::CopyPart {
                        connection_id: *connection_id,
                        source_file_id: source_file_id.clone(),
                        large_file_id: file_id.clone(),
                        part_number: slice.number,
                        source_offset: slice.offset,
                        source_len: slice.len,
                    },
                    None,
                ))),
                None => {
                    // Stage 3 — every slice is absorbed: assemble. The sha1
                    // array is the absorbed (server-echoed) digests in plan
                    // order; no whole-file re-read exists — the engine never
                    // held the source bytes (server-side copy).
                    if large.completed.len() != plan.len() {
                        return Err(ConnectionError::InvalidResponse {
                            what: "multipart completed parts != plan length (state bug)".into(),
                        });
                    }
                    let part_sha1s: Vec<String> = large
                        .completed
                        .iter()
                        .map(|(_, sha1)| sha1.clone())
                        .collect();
                    Ok(Some((
                        TransferOp::FinishLargeFile {
                            connection_id: *connection_id,
                            file_id: file_id.clone(),
                            part_sha1s,
                        },
                        None,
                    )))
                }
            }
        }
        JobSpec::DeleteVersions {
            connection_id,
            targets,
            ..
        } => {
            // The plan is frozen at enqueue; delete strictly in wire order
            // — one `b2_delete_file_version` per unseen target. The shell
            // (absorbed ids) decides the resume point — restarting from
            // scratch would re-delete already-deleted versions (irreversible;
            // only the crash-window not_found tolerance below may absorb a
            // delete for an already-gone version). Empty plan: an enqueue
            // bug — the surface refuses empty walks, so fail loud.
            if targets.is_empty() {
                return Err(ConnectionError::InvalidResponse {
                    what: "permanent-delete job has an empty plan (enqueue bug)".into(),
                });
            }
            let progress = delete.ok_or_else(|| ConnectionError::InvalidResponse {
                what: "permanent-delete job has no progress record (enqueue bug)".into(),
            })?;
            match targets
                .iter()
                .position(|t| !progress.deleted.iter().any(|id| id == &t.file_id))
            {
                // Every frozen target absorbed — stream exhausted.
                None => Ok(None),
                Some(index) => Ok(Some((
                    TransferOp::DeleteFile {
                        connection_id: *connection_id,
                        file_id: targets[index].file_id.clone(),
                        file_name: targets[index].file_name.clone(),
                    },
                    None,
                ))),
            }
        }
        JobSpec::UploadLarge {
            connection_id,
            bucket_id,
            file_name,
            content_type,
            source,
            plan,
            expected_sha1: _, // consulted by verify_integrity, not the loader
        } => {
            let large = large.ok_or_else(|| ConnectionError::InvalidResponse {
                what: "multipart job has no progress record (enqueue bug)".into(),
            })?;
            // Stage 1 — the unfinished file does not exist yet.
            let Some(file_id) = &large.file_id else {
                return Ok(Some((
                    TransferOp::StartLargeFile {
                        connection_id: *connection_id,
                        bucket_id: bucket_id.clone(),
                        file_name: file_name.clone(),
                        content_type: content_type.clone(),
                    },
                    None,
                )));
            };
            if large.finished {
                // Stage 4 — the finish receipt is absorbed: stream exhausted.
                return Ok(None);
            }
            // Stage 2 — first part not yet absorbed. Strictly in plan order;
            // skipped numbers are integrity violations, not skips.
            match plan
                .iter()
                .find(|s| !large.completed.iter().any(|(n, _)| *n == s.number))
            {
                Some(slice) => {
                    let payload = read_source_slice(source, slice.offset, slice.len).await?;
                    let prepared_sha1 = sha1_hex(&payload);
                    Ok(Some((
                        TransferOp::UploadPart {
                            connection_id: *connection_id,
                            file_id: file_id.clone(),
                            part_number: slice.number,
                            payload,
                        },
                        Some(prepared_sha1),
                    )))
                }
                None => {
                    // Stage 3 — every part is absorbed: assemble. The sha1
                    // array is the absorbed (server-acknowledged) digests in
                    // plan order; the prepared digest is a WHOLE-FILE re-read
                    // (mutation law — parts read at different times could
                    // otherwise assemble a file that never existed on disk).
                    if large.completed.len() != plan.len() {
                        return Err(ConnectionError::InvalidResponse {
                            what: "multipart completed parts != plan length (state bug)".into(),
                        });
                    }
                    let part_sha1s: Vec<String> = large
                        .completed
                        .iter()
                        .map(|(_, sha1)| sha1.clone())
                        .collect();
                    let whole = read_source(source).await?;
                    let whole_sha1 = sha1_hex(&whole);
                    Ok(Some((
                        TransferOp::FinishLargeFile {
                            connection_id: *connection_id,
                            file_id: file_id.clone(),
                            part_sha1s,
                        },
                        Some(whole_sha1),
                    )))
                }
            }
        }
        JobSpec::Download {
            connection_id,
            file_id,
            file_name,
            ..
        } => Ok(Some((
            TransferOp::DownloadFile {
                connection_id: *connection_id,
                file_id: file_id.clone(),
                file_name: file_name.clone(),
            },
            None,
        ))),
    }
}

/// Read the whole source (bytes or file). Small-upload prep only.
async fn read_source(source: &PayloadSource) -> Result<Arc<Vec<u8>>, ConnectionError> {
    match source {
        PayloadSource::Memory(bytes) => Ok(Arc::clone(bytes)),
        PayloadSource::File(path) => {
            let bytes =
                tokio::fs::read(path)
                    .await
                    .map_err(|e| ConnectionError::InvalidResponse {
                        what: format!("reading upload source {path:?}: {e}"),
                    })?;
            Ok(Arc::new(bytes))
        }
    }
}

/// Read exactly one planned slice of the source, at attempt time.
async fn read_source_slice(
    source: &PayloadSource,
    offset: u64,
    len: u64,
) -> Result<Arc<Vec<u8>>, ConnectionError> {
    match source {
        PayloadSource::Memory(bytes) => {
            let start = usize::try_from(offset).map_err(|e| ConnectionError::InvalidResponse {
                what: format!("part offset {offset} out of range: {e}"),
            })?;
            let end = start
                .checked_add(len as usize)
                .filter(|&end| end <= bytes.len())
                .ok_or_else(|| ConnectionError::InvalidResponse {
                    what: format!(
                        "part slice [{offset}..] len {len} runs past the memory payload ({} B)",
                        bytes.len()
                    ),
                })?;
            Ok(Arc::new(bytes[start..end].to_vec()))
        }
        PayloadSource::File(path) => {
            let mut file = tokio::fs::File::open(path).await.map_err(|e| {
                ConnectionError::InvalidResponse {
                    what: format!("opening upload source {path:?}: {e}"),
                }
            })?;
            file.seek(SeekFrom::Start(offset)).await.map_err(|e| {
                ConnectionError::InvalidResponse {
                    what: format!("seeking upload source {path:?} to {offset}: {e}"),
                }
            })?;
            let mut buf = vec![0u8; len as usize];
            file.read_exact(&mut buf)
                .await
                .map_err(|e| ConnectionError::InvalidResponse {
                    what: format!("reading {len} B part slice at {offset} from {path:?}: {e}"),
                })?;
            Ok(Arc::new(buf))
        }
    }
}

/// Snapshot a job's multipart progress (None for non-multipart jobs).
fn large_progress_of<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> Option<LargeJobProgress> {
    let jobs = inner.jobs.lock().expect("engine: jobs lock");
    jobs.get(&job_id)?.large.as_ref().cloned()
}

/// Copy/move stage snapshot (CopyMove only) — the loader's gate between the
/// copy and delete legs.
fn copy_stage_of<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> Option<CopyMoveProgress> {
    let jobs = inner.jobs.lock().expect("engine: jobs lock");
    jobs.get(&job_id)?.copy_move.as_ref().cloned()
}

/// Permanent-delete progress snapshot (DeleteVersions only) — the loader's
/// resume point after a crash/pause: the first plan target whose id is not
/// yet absorbed.
fn delete_stage_of<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> Option<DeleteVersionsProgress> {
    let jobs = inner.jobs.lock().expect("engine: jobs lock");
    jobs.get(&job_id)?.delete_versions.as_ref().cloned()
}

/// Absorb a verified receipt into job state. Returns Err on structural
/// mismatches (receipt for the wrong op shape, unknown file id) — those are
/// executor-contract bugs and fail loud, never retry.
///
/// Multipart absorption is the T011 resume hook: absorbed parts survive
/// pause/resume (the record lives in jobs map, not the task scope), so a
/// resumed job continues at the NEXT part and never re-rolls completed
/// work. Progress events publish only on byte delta (parts without bytes —
/// Start — are silent; the finish carries the plan total).
fn absorb_receipt<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
    spec: &JobSpec,
    receipt: &OpReceipt,
) -> Result<(), String> {
    let bytes_new = match receipt {
        OpReceipt::Uploaded { .. } | OpReceipt::Downloaded { .. } => receipt.bytes_done(),
        OpReceipt::Copied { bytes, .. } => {
            // Stage flag only — bytes flow through the small-op absolute law
            // (record_progress SETS, so a re-copy retry cannot double-count).
            // TrashMove shares the law: its copy gate lives in copy_move
            // TOO (record_progress inits both records for trash jobs), so
            // the flag survives resume and the delete gate reads it.
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            let record = jobs
                .get_mut(&job_id)
                .ok_or_else(|| "job record vanished".to_string())?;
            let stage = record
                .copy_move
                .as_mut()
                .ok_or_else(|| "copy receipt for a non-copy/move job".to_string())?;
            if stage.copied {
                return Err("executor copied the same job twice (contract bug)".to_string());
            }
            stage.copied = true;
            *bytes
        }
        OpReceipt::Deleted { file_id } => match spec {
            // Copy/move delete leg: stage-flag flow, plus the new id law —
            // the receipt must name the job's OWN source version (a stray
            // delete under a move is a wire-contract bug, loud).
            JobSpec::CopyMove { source_file_id, .. } => {
                let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
                let record = jobs
                    .get_mut(&job_id)
                    .ok_or_else(|| "job record vanished".to_string())?;
                let stage = record
                    .copy_move
                    .as_mut()
                    .ok_or_else(|| "delete receipt for a non-copy/move job".to_string())?;
                if !stage.copied {
                    return Err(
                        "delete receipt before the copy was absorbed (contract bug)".to_string(),
                    );
                }
                if stage.deleted {
                    return Err("executor deleted the same job twice (contract bug)".to_string());
                }
                if file_id != source_file_id {
                    return Err(format!(
                        "delete receipt names {file_id}, expected move source {source_file_id} (contract bug)"
                    ));
                }
                stage.deleted = true;
                0
            }
            // CopyLarge move leg: the same flag container, but the gate is
            // the multipart FINISH (not a copy receipt) — the destination
            // must be fully assembled before the source version goes.
            JobSpec::CopyLarge { source_file_id, .. } => {
                let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
                let record = jobs
                    .get_mut(&job_id)
                    .ok_or_else(|| "job record vanished".to_string())?;
                let stage = record
                    .copy_move
                    .as_mut()
                    .ok_or_else(|| "delete receipt for a non-copy/move job".to_string())?;
                let large = record.large.as_ref().ok_or_else(|| {
                    "delete receipt for a copy-large job with no ledger (contract bug)".to_string()
                })?;
                if !large.finished {
                    return Err(
                        "delete receipt before the finish was absorbed (contract bug)".to_string(),
                    );
                }
                if stage.deleted {
                    return Err("executor deleted the same job twice (contract bug)".to_string());
                }
                if file_id != source_file_id {
                    return Err(format!(
                        "delete receipt names {file_id}, expected move source {source_file_id} (contract bug)"
                    ));
                }
                stage.deleted = true;
                0
            }
            // Trash delete (T028 s3): CopyMove's gate (the copy receipt)
            // + DeleteVersions' law (one absorbed target per receipt, in
            // the frozen plan order; the head IS a target). Bytes count
            // ONLY for non-head targets — the head's bytes were already
            // counted by its copy (bytes_total never double-counts).
            JobSpec::TrashMove {
                source_file_id,
                targets,
                ..
            } => {
                let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
                let record = jobs
                    .get_mut(&job_id)
                    .ok_or_else(|| "job record vanished".to_string())?;
                if !record
                    .copy_move
                    .as_ref()
                    .map(|c| c.copied)
                    .unwrap_or(false)
                {
                    return Err(
                        "delete receipt before the copy was absorbed (contract bug)".to_string(),
                    );
                }
                let progress = record
                    .delete_versions
                    .as_mut()
                    .ok_or_else(|| "delete receipt for a non-trash job".to_string())?;
                let index = targets
                    .iter()
                    .position(|t| !progress.deleted.iter().any(|id| id == &t.file_id))
                    .ok_or_else(|| {
                        "executor deleted more versions than the plan holds (contract bug)"
                            .to_string()
                    })?;
                if targets[index].file_id != *file_id {
                    return Err(format!(
                        "delete receipt names {file_id} but the staged target was {} (delete-order violation/contract bug)",
                        targets[index].file_id
                    ));
                }
                progress.deleted.push(file_id.clone());
                // Non-head target: progress accumulates like perm-delete;
                // the head's bytes were already counted by its copy.
                if targets[index].file_id != *source_file_id {
                    record.bytes_done += targets[index].bytes;
                    let bytes_total = record.spec.bytes_total();
                    let done = record.bytes_done;
                    inner.events.publish(Arc::new(TransferEvent::Progress {
                        job_id,
                        bytes_done: done,
                        bytes_total,
                    }));
                }
                0
            }
            // Permanent delete: absorb ONE plan target per receipt, in the
            // plan's frozen order. The receipt must name exactly the first
            // non-absorbed target — an absorbed id again (double delete),
            // a not-yet-staged later target, or a foreign id are all
            // contract bugs, loud. Bytes accumulate (multipart pattern —
            // the arm sums and publishes; record_progress would SET and
            // clobber the accumulated total).
            JobSpec::DeleteVersions { targets, .. } => {
                let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
                let record = jobs
                    .get_mut(&job_id)
                    .ok_or_else(|| "job record vanished".to_string())?;
                let progress = record
                    .delete_versions
                    .as_mut()
                    .ok_or_else(|| "delete receipt for a non-perm-delete job".to_string())?;
                let index = targets
                    .iter()
                    .position(|t| !progress.deleted.iter().any(|id| id == &t.file_id))
                    .ok_or_else(|| {
                        "executor deleted more versions than the plan holds (contract bug)"
                            .to_string()
                    })?;
                if targets[index].file_id != *file_id {
                    return Err(format!(
                        "delete receipt names {file_id} but the staged target was {} (delete-order violation/contract bug)",
                        targets[index].file_id
                    ));
                }
                progress.deleted.push(file_id.clone());
                let bytes_total = record.spec.bytes_total();
                record.bytes_done += targets[index].bytes;
                let done = record.bytes_done;
                inner.events.publish(Arc::new(TransferEvent::Progress {
                    job_id,
                    bytes_done: done,
                    bytes_total,
                }));
                0
            }
            _ => {
                return Err("delete receipt for a non-delete job shape (contract bug)".to_string())
            }
        },
        OpReceipt::LargeFileStarted { file_id } => {
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            let record = jobs
                .get_mut(&job_id)
                .ok_or_else(|| "job record vanished".to_string())?;
            let large = record
                .large
                .as_mut()
                .ok_or_else(|| "LargeFileStarted receipt for non-multipart job".to_string())?;
            if large.file_id.is_some() {
                return Err("executor started the large file twice (contract bug)".to_string());
            }
            large.file_id = Some(file_id.clone());
            0
        }
        OpReceipt::PartUploaded {
            part_number,
            sha1,
            bytes,
        } => {
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            let record = jobs
                .get_mut(&job_id)
                .ok_or_else(|| "job record vanished".to_string())?;
            let large = record
                .large
                .as_mut()
                .ok_or_else(|| "PartUploaded receipt for non-multipart job".to_string())?;
            if large.finished {
                return Err("part receipt after finish was absorbed (contract bug)".to_string());
            }
            if large.completed.iter().any(|(n, _)| n == part_number) {
                return Err(format!(
                    "executor uploaded part {part_number} twice (contract bug)"
                ));
            }
            large.completed.push((*part_number, sha1.clone()));
            // Progress ACCUMULATES for multipart (each part adds its bytes;
            // small-op law sets absolute values — different receipt shape,
            // different rule). The reporter callback is not involved here:
            // engine-side absorb is authoritative for part boundaries.
            let bytes_total = record.spec.bytes_total();
            record.bytes_done += bytes;
            inner.events.publish(Arc::new(TransferEvent::Progress {
                job_id,
                bytes_done: record.bytes_done,
                bytes_total,
            }));
            0
        }
        OpReceipt::LargeFileFinished {
            file_id,
            total_bytes,
        } => {
            let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
            let record = jobs
                .get_mut(&job_id)
                .ok_or_else(|| "job record vanished".to_string())?;
            let large = record
                .large
                .as_mut()
                .ok_or_else(|| "LargeFileFinished receipt for non-multipart job".to_string())?;
            let expected_file_id = large.file_id.as_ref().ok_or_else(|| {
                "finish receipt before the file was started (contract bug)".to_string()
            })?;
            if file_id != expected_file_id {
                return Err(format!(
                    "finish receipt file id {file_id} != started file id {expected_file_id}"
                ));
            }
            let planned = spec.bytes_total();
            if *total_bytes != planned {
                return Err(format!("finished size {total_bytes} != planned {planned}"));
            }
            large.finished = true;
            if record.bytes_done != planned {
                record.bytes_done = planned;
                inner.events.publish(Arc::new(TransferEvent::Progress {
                    job_id,
                    bytes_done: planned,
                    bytes_total: planned,
                }));
            }
            0
        }
        OpReceipt::Cancelled { .. } => return Err(
            "Cancelled receipt cannot be absorbed (cleanup-only receipt got into a transfer loop)"
                .to_string(),
        ),
        // Reconcile-only receipt — consumed by the sweep, never routed
        // through a job's transfer loop. Reaching here is a contract bug.
        OpReceipt::UnfinishedListed { .. } => return Err(
            "UnfinishedListed receipt cannot be absorbed (reconcile-only receipt got into a transfer loop)"
                .to_string(),
        ),
    };
    if bytes_new > 0 {
        record_progress(inner, job_id, bytes_new);
    }
    Ok(())
}

/// Settle a Cancelled job, after cleaning up any half-built server-side
/// transfer. Both the record check and the transition are idempotent: this
/// can run from a job task's checkpoint OR from a spawned cleanup (and an
/// already-missing record is a settled race — ignore it).
async fn settle_cancelled_with_cleanup<E: TransferOpExecutor + 'static>(
    inner: Arc<EngineInner<E>>,
    job_id: JobId,
) {
    // (connection_id, half-built server-side transfer id). `None` file id:
    // nothing to cancel on B2. Small uploads are a single POST — either
    // complete or absent; no cancel primitive exists, nothing owed.
    let (conn, large_file_id) = {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let Some(record) = jobs.get_mut(&job_id) else {
            return; // settled by the racer — idempotent no-op
        };
        // Half-built server-side transfer: started, unfinished. Small
        // uploads are a single POST — either complete or absent, no cancel
        // primitive, nothing owed.
        let half = record
            .large
            .as_ref()
            .filter(|l| l.file_id.is_some() && !l.finished)
            .and_then(|l| l.file_id.clone());
        (record.spec.connection_id(), half)
    };
    if let Some(file_id) = large_file_id {
        // Best-effort per plan §9: a failed cancel does NOT flip the job's
        // outcome (cancelled is what the user asked for). The orphan stays
        // visible server-side via list_unfinished_large_files (sweep hook).
        // Silently — failure text lives in the executor error, the job
        // settles Cancelled either way.
        let _ = inner
            .executor
            .execute(
                TransferOp::CancelUpload {
                    connection_id: conn,
                    file_id,
                },
                ProgressReporter::new(Arc::new(|_| {})),
            )
            .await;
    }
    finish_cancelled(&inner, job_id);
}

fn progress_reporter<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> ProgressReporter {
    // Display-only fold: the callback carries PART-LOCAL streaming bytes on
    // the multipart part path (small-op and download paths never call it).
    // The absorbed base is captured from the record at construction; the
    // fold is PUBLISHED but never written back — absorb_receipt stays the
    // sole writer of `bytes_done`, so a fold from an attempt that later
    // fails cannot clobber the ledger.
    let (bytes_total, base) = {
        let jobs = inner.jobs.lock().expect("engine: jobs lock");
        jobs.get(&job_id)
            .map(|record| (record.spec.bytes_total(), record.bytes_done))
            .unwrap_or((0, 0))
    };
    let inner = Arc::clone(inner);
    ProgressReporter::new(Arc::new(move |part_local: u64| {
        let bytes_done = base + part_local;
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
    let summary = {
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
        let summary = summary_of(&record.spec, job_id, &outcome, record.bytes_done);
        self_publish(inner, job_id, from, JobState::Done);
        summary
    };
    inner
        .events
        .publish(Arc::new(TransferEvent::Completed { job_id, outcome }));
    inner.history.record(&summary);
    // T011 settled-clear law alongside the history write: no shell, no
    // ledger row — a settled job is no longer resumable.
    inner.checkpoints.clear(job_id);
}

fn finish_cancelled<E: TransferOpExecutor>(inner: &Arc<EngineInner<E>>, job_id: JobId) {
    let outcome = JobOutcome::Cancelled;
    let summary = {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs.get_mut(&job_id);
        let Some(record) = record else {
            return; // settled + reaped by the racer
        };
        if record.state != JobState::Cancelling {
            // Another path already settled (or reaped) it — early return
            // keeps settlement idempotent across cleanup-vs-task races.
            return;
        }
        record.state = JobState::Done;
        record.outcome = Some(outcome.clone());
        summary_of(&record.spec, job_id, &outcome, record.bytes_done)
    };
    self_publish(inner, job_id, JobState::Cancelling, JobState::Done);
    inner
        .events
        .publish(Arc::new(TransferEvent::Completed { job_id, outcome }));
    inner.history.record(&summary);
    // T011 settled-clear law (mirrors settle_completed).
    inner.checkpoints.clear(job_id);
}

/// Sync core of failure settlement. Returns `false` when the job was
/// concurrently CANCELLED — in that case the cancel path owns the settle
/// (Cancelling → Failed is illegal; the cancel-cleanup finishes the job
/// Cancelled and the failure detail loses the race, by design: the user's
/// explicit cancel wins).
fn finish_failed<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
    error: String,
) -> bool {
    let outcome = JobOutcome::Failed(error.clone());
    let summary = {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let Some(record) = jobs.get_mut(&job_id) else {
            return true; // reaped by the racer — nothing to publish
        };
        if record.state == JobState::Cancelling {
            // Cancel-vs-fail race: cancel wins; caller must settle it.
            return false;
        }
        let from = record.state;
        assert!(
            from.can_transition_to(JobState::Failed),
            "engine: Failed-from-{from:?} is illegal for job {job_id}"
        );
        record.state = JobState::Failed;
        record.outcome = Some(outcome.clone());
        let summary = summary_of(&record.spec, job_id, &outcome, record.bytes_done);
        self_publish(inner, job_id, from, JobState::Failed);
        summary
    };
    inner
        .events
        .publish(Arc::new(TransferEvent::Failed { job_id, error }));
    inner.history.record(&summary);
    // T011 settled-clear law: a failed multipart's absorbed progress is
    // FORGOTTEN (its cleanup already cancelled the wire object) — a requeue
    // starts fresh and recovery never resurrects dead server state.
    inner.checkpoints.clear(job_id);
    true
}

/// T011 slice 2 — recovery-reconcile flip: a still-Paused recovered shell
/// whose half-built wire file is gone from the bucket fails loud. Same
/// settle shape as `finish_failed` but strictly state-guarded (no assert):
/// the user may have resumed (or reaped) the job between the scan and the
/// sweep — in that window the flip silently no-ops and the job's own wire
/// ops own any failure. A requeue after this failure starts fresh (the
/// server state that would have made resume possible is gone).
pub(super) fn finish_paused_reconcile<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
    file_id: &str,
    error: String,
) {
    let outcome = JobOutcome::Failed(error.clone());
    let summary = {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let Some(record) = jobs.get_mut(&job_id) else {
            return; // interrupted row — job never lived in this boot
        };
        if record.state != JobState::Paused {
            return; // resumed/raced — its own wire ops own failure now
        }
        let Some(large) = record.large.as_ref() else {
            return;
        };
        if large.file_id.as_deref() != Some(file_id) {
            return; // shell moved on — not this reconcile's claim anymore
        }
        record.state = JobState::Failed;
        record.outcome = Some(outcome.clone());
        let summary = summary_of(&record.spec, job_id, &outcome, record.bytes_done);
        self_publish(inner, job_id, JobState::Paused, JobState::Failed);
        summary
    };
    inner
        .events
        .publish(Arc::new(TransferEvent::Failed { job_id, error }));
    inner.history.record(&summary);
    // Both rows cleared (T011 settled-clear law) — nothing to resume.
    inner.checkpoints.clear(job_id);
    eprintln!(
        "recovery reconcile: job {job_id} failed loud — no unfinished file {file_id} on the server"
    );
}

/// Settle a failed job, after cleaning up any half-built server-side
/// transfer (a multipart job can fail with parts already on B2 — an
/// unfinished large file must never be silently orphaned by a failure).
async fn settle_failed_with_cleanup<E: TransferOpExecutor + 'static>(
    inner: Arc<EngineInner<E>>,
    job_id: JobId,
    error: String,
) {
    let (conn, large_file_id) = {
        let mut jobs = inner.jobs.lock().expect("engine: jobs lock");
        let Some(record) = jobs.get_mut(&job_id) else {
            return;
        };
        let half = record
            .large
            .as_ref()
            .filter(|l| l.file_id.is_some() && !l.finished)
            .and_then(|l| l.file_id.clone());
        (record.spec.connection_id(), half)
    };
    if !finish_failed(&inner, job_id, error) {
        // Cancel-vs-fail race: cancel wins and its cleanup path owns both
        // the settle and the best-effort server-side cancel.
        settle_cancelled_with_cleanup(inner, job_id).await;
        return;
    }
    // Failure won the settle: best-effort cancel of any half-built
    // server-side transfer so failures never orphan unfinished large
    // files (a missed cancel is swept via list_unfinished_large_files,
    // T011 plan).
    if let Some(file_id) = large_file_id {
        let _ = inner
            .executor
            .execute(
                TransferOp::CancelUpload {
                    connection_id: conn,
                    file_id,
                },
                ProgressReporter::new(Arc::new(|_| {})),
            )
            .await;
    }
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
        (
            JobSpec::UploadLarge {
                expected_sha1: _, // per-part law uses only prepared vs receipt
                file_name,
                ..
            },
            OpReceipt::PartUploaded {
                part_number,
                sha1: receipt_sha1,
                ..
            },
        ) => {
            // Per-part law: prepared digest (the engine's own digest of the
            // slice bytes it handed to the executor) must equal the digest
            // the server acknowledged for that part number.
            let Some(prepared) = prepared_sha1 else {
                return Err(format!(
                    "integrity: large upload part {part_number} of {file_name} has no prepared digest"
                ));
            };
            if receipt_sha1 != prepared {
                return Err(format!(
                    "integrity: large upload part {part_number} of {file_name} receipt sha1 {receipt_sha1} != prepared {prepared}"
                ));
            }
            Ok(())
        }
        (JobSpec::UploadLarge { .. }, OpReceipt::LargeFileStarted { .. }) => Ok(()),
        (
            JobSpec::UploadLarge {
                expected_sha1,
                file_name,
                ..
            },
            OpReceipt::LargeFileFinished { .. },
        ) => {
            // Whole-file mutation law: multipart receipts carry no whole-file
            // digest, so the engine re-digested the source at finish-prep
            // time (`prepared_sha1`). When the spec declares expected_sha1,
            // the assembled file must equal it — a file mutated between part
            // reads NEVER finishes silently.
            let Some(prepared) = prepared_sha1 else {
                return Err(format!(
                    "integrity: large upload finish of {file_name} has no whole-file digest"
                ));
            };
            if let Some(expected) = expected_sha1
                && prepared != *expected
            {
                return Err(format!(
                    "integrity: large upload {file_name} assembled sha1 {prepared} != expected {expected}"
                ));
            }
            Ok(())
        }
        (
            JobSpec::CopyMove {
                expected_sha1,
                expected_bytes,
                dest_file_name,
                ..
            }
            | JobSpec::TrashMove {
                expected_sha1,
                expected_bytes,
                dest_file_name,
                ..
            },
            OpReceipt::Copied {
                sha1: receipt_sha1,
                bytes,
                ..
            },
        ) => {
            // Size gate: the server-echoed copy length must equal the
            // cache-listed source length. Digest gate: copy receipts carry
            // a REAL sha1 for uploaded sources but `none` for
            // parts-assembled ones (None here) — verify when comparable,
            // never invent (the "none" law).
            if let (Some(expected), Some(receipt)) =
                (expected_sha1.as_deref(), receipt_sha1.as_deref())
                && receipt != expected
            {
                return Err(format!(
                    "integrity: copy {dest_file_name} receipt sha1 {receipt} != expected {expected}"
                ));
            }
            if let Some(expected) = expected_bytes
                && *bytes != *expected
            {
                return Err(format!(
                    "integrity: copy {dest_file_name} receipt length {bytes} != expected {expected}"
                ));
            }
            Ok(())
        }
        (JobSpec::CopyMove { .. }, OpReceipt::Deleted { .. }) => Ok(()),
        // Trash: the id/order laws live in the absorb's deleted arm.
        (JobSpec::TrashMove { .. }, OpReceipt::Deleted { .. }) => Ok(()),
        // CopyLarge part receipts are server echoes — the engine never held
        // the source bytes, so there is no prepared digest to compare (the
        // "verify when comparable, never invent" law). Order/duplication/
        // finish-total laws live in the absorb, which is authoritative.
        (JobSpec::CopyLarge { .. }, OpReceipt::PartUploaded { .. }) => Ok(()),
        (JobSpec::CopyLarge { .. }, OpReceipt::LargeFileStarted { .. }) => Ok(()),
        (JobSpec::CopyLarge { .. }, OpReceipt::LargeFileFinished { .. }) => Ok(()),
        (JobSpec::CopyLarge { .. }, OpReceipt::Deleted { .. }) => Ok(()),
        (JobSpec::CopyLarge { .. }, OpReceipt::Copied { .. }) => {
            Err("integrity: a one-call copy receipt cannot settle a sliced copy job".to_string())
        }
        // Perm-delete receipts carry no digestable content — the id/order
        // laws live in the absorb (T017 slice 3).
        (JobSpec::DeleteVersions { .. }, OpReceipt::Deleted { .. }) => Ok(()),
        (JobSpec::Upload { .. }, OpReceipt::Cancelled { .. })
        | (JobSpec::Download { .. }, OpReceipt::Cancelled { .. })
        | (JobSpec::UploadLarge { .. }, OpReceipt::Cancelled { .. })
        | (JobSpec::CopyMove { .. }, OpReceipt::Cancelled { .. })
        | (JobSpec::CopyLarge { .. }, OpReceipt::Cancelled { .. })
        | (JobSpec::TrashMove { .. }, OpReceipt::Cancelled { .. }) => Err(format!(
            "integrity: transport returned {receipt:?} for a {:?} job — wire-contract violation",
            spec.kind()
        )),
        (spec, receipt) => Err(format!(
            "integrity: receipt kind {receipt:?} cannot settle a {:?} job",
            spec.kind()
        )),
    }
}

// ------------------------------------------------------------ checkpoints

/// Serialize a job's current durable surface: ledger row + shell JSON.
/// Laws (T011 slice 1):
/// - The snapshot is read under the jobs lock and saved OUTSIDE it (the
///   history-sink discipline applies to all sinks).
/// - Shell JSON mirrors `PersistedSpec` PATHS exactly; multipart progress
///   rides in the `large` field. `bytes_done` is NOT persisted — small
///   jobs resume as re-runs (claim-time byte reset), multipart progress
///   is recomputed from the completed part receipts.
fn checkpoint_snapshot<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> Result<(crate::db::JobRecord, String), String> {
    let (row, json) = {
        let jobs = inner.jobs.lock().expect("engine: jobs lock");
        let record = jobs.get(&job_id).ok_or_else(|| {
            format!("checkpoint: job {job_id} already reaped (settled by a racer)")
        })?;
        let row = ledger_row_of(job_id, &record.spec, record.large.as_ref());
        // CopyLarge's move-leg flag is the only copy-side state that
        // persists: the multipart copy state rides `large` above, and
        // CopyMove keeps its restart-at-copy law (nothing persisted).
        let copy_large_delete_done = matches!(record.spec, JobSpec::CopyLarge { .. }).then(|| {
            record
                .copy_move
                .as_ref()
                .map(|c| c.deleted)
                .unwrap_or(false)
        });
        let payload = payload_of(
            &record.spec,
            record.large.as_ref(),
            record.delete_versions.as_ref(),
            copy_large_delete_done,
        );
        let json = payload
            .to_json()
            .map_err(|e| format!("checkpoint: serializing shell for job {job_id}: {e}"))?;
        (row, json)
    };
    Ok((row, json))
}

/// One save = ledger row + shell through the sink (upsert — every call
/// overwrites the previous durable state wholesale).
fn persist_checkpoint<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
) -> Result<(), String> {
    let (row, json) = checkpoint_snapshot(inner, job_id)?;
    inner
        .checkpoints
        .save(&row, &json)
        .map_err(|e| format!("checkpoint: persisting job {job_id}: {e}"))
}

/// T017 slice-3 crash-window classification: a delete that came back
/// `not_found` for a version that WAS staged. Only the documented b2
/// `not_found` code matches — any transport failure or other API error
/// stays a real error (retry/fail path). `Downloaded`-style silent
/// success is impossible: this only ever runs on the Err path.
fn is_version_already_gone(err: &ConnectionError) -> bool {
    matches!(err, ConnectionError::B2 { code, .. } if code == "not_found")
}

/// The file id of the FIRST non-absorbed plan target (None = plan already
/// fully absorbed) — the crash-window tolerance's absorb target. Reuses
/// the loader's own position logic; it can only be Some when a delete is
/// genuinely staged next.
fn staged_unabsorbed_target<E: TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    job_id: JobId,
    spec: &JobSpec,
) -> Option<String> {
    let targets = match spec {
        JobSpec::DeleteVersions { targets, .. } | JobSpec::TrashMove { targets, .. } => targets,
        _ => return None,
    };
    let progress = delete_stage_of(inner, job_id)?;
    targets
        .iter()
        .position(|t| !progress.deleted.iter().any(|id| id == &t.file_id))
        .map(|index| targets[index].file_id.clone())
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
