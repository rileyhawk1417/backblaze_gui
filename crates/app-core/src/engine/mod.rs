//! Transfer engine (T010) — the plan §9 critical component, headless per
//! D2: *the engine must be hostable while no UI engine is alive*, Flutter
//! is one client of it, never its host.
//!
//! Slice-1 laws (plan/tasks/T010-transfer-engine-core.md):
//! 1. **Client-agnostic.** The engine never imports `b2-client`; all wire
//!    work goes through the [`TransferOpExecutor`] seam. The real executor
//!    lands in slice 2; tests drive fakes; everything stays provable
//!    headless.
//! 2. **Attach/detach never affects the engine** — broadcast events +
//!    snapshot-on-attach (events.rs).
//! 3. **Pause/cancel are checkpoint-bound** — between ops, never
//!    interrupting (core.rs).
//! 4. **Taxonomy-aware retry, never doubled** (retry.rs).
//! 5. **Budgets per connection under one global semaphore** (budget.rs).

mod batch;
mod budget;
mod checkpoint;
mod core;
mod events;
mod executor;
mod history;
mod job;
mod recovery;
mod retry;
#[cfg(test)]
mod tests;

pub use batch::{
    AUTO_CONTENT_TYPE, Batch, BatchId, BatchKind, BatchSnapshot, BatchState, DirFile, SkippedChild,
    derive_snapshot, walk_directory,
};
pub use budget::{BudgetConfig, BudgetPermit, Budgets};
pub use checkpoint::{
    CHECKPOINT_PAYLOAD_VERSION, CheckpointPayload, CheckpointSink, DbCheckpoints, LoadedLedger,
    MemoryCheckpoints, NoopCheckpoints, PersistedSpec, ledger_row_of, payload_of,
    spec_from_persisted,
};
pub use core::{CopyMoveProgress, EngineHandle};
pub use events::{EventBus, TransferEvent};
pub use executor::{
    OpFuture, OpReceipt, ProgressReporter, TransferOp, TransferOpExecutor, UnfinishedFile,
};
pub use history::{DbHistory, NoopHistory, TransferHistory, TransferSummary};
pub use job::{
    ConnectionId, DeleteTarget, JobId, JobKind, JobOutcome, JobSnapshot, JobSpec, JobState,
    PartSlice, PayloadSource,
};
pub use recovery::{RecoveryAction, RecoveryOutcome};
pub use retry::RetryPolicy;
