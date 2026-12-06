//! Job model — one transfer job = one B2 file operation with a lifecycle
//! state machine (T010 slice 1).
//!
//! Law: the state machine is small and enforced. Every transition goes
//! through [`JobState::can_transition_to`] — including the engine's own
//! internal sets (they `expect()` on it), so an illegal move is a panic in
//! tests and a bug in production, never silent state drift.

pub type JobId = u64;

use std::sync::Arc;

/// Engine-local handle for one stored connection. The engine never queries
/// credentials — it drives ops; the executor (slice 2) resolves the session.
pub type ConnectionId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Upload,
    Download,
    /// Server-side `b2_copy_file` (rename/copy primitive).
    Copy,
    /// Copy + source-version delete (the move verb).
    Move,
    /// Permanent delete of one key's whole version stack (T017 slice 3).
    PermDelete,
    /// Recycle-bin delete (T028 slice 3): copy head → trash/<key>, then
    /// delete the original's whole stack (park-then-destroy, one job).
    TrashMove,
}

/// Where an upload's bytes come from. Disk IO is the ENGINE's job (law:
/// b2-client never touches the filesystem — payloads arrive/leave as
/// bytes); the engine reads files at op-prep time and fails loud on IO
/// errors (non-retryable — a missing file will not fix itself).
#[derive(Debug, Clone)]
pub enum PayloadSource {
    /// Bytes already in memory (tests, small buffers).
    Memory(std::sync::Arc<Vec<u8>>),
    /// Bytes read from disk. Re-read per attempt on purpose: a retry sends
    /// the file as it exists NOW, not as it existed when the job was made.
    File(std::path::PathBuf),
}

impl PayloadSource {
    /// Best-effort size for display data (snapshot `bytes_total`); 0 when
    /// the file does not exist (yet) — the op will fail loud when read.
    pub fn approx_bytes(&self) -> u64 {
        match self {
            PayloadSource::Memory(bytes) => bytes.len() as u64,
            PayloadSource::File(path) => std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        }
    }
}

/// One frozen delete target from the enqueue-time versions walk (T017
/// slice 3): the plan is the walk's raw wire output, order preserved.
/// `bytes` is the row's content length (markers report 0) — the job's
/// byte budget, and the honest number the history row reports.
#[derive(Debug, Clone)]
pub struct DeleteTarget {
    pub file_id: String,
    pub file_name: String,
    pub bytes: u64,
}

/// One planned part of a large upload: `number` is the b2 part number
/// (1-based), `offset`/`len` carve the source file. Slices are contiguous
/// and strictly ordered — the engine uploads them in plan order and refuses
/// out-of-order part receipts (integrity law).
///
/// The plan lives in app-core (engine never imports b2-client): callers
/// build it with `b2_client::large_files::plan_large_parts` using the
/// session's `absoluteMinimumPartSize`/`recommendedPartSize` snapshot.
#[derive(Debug, Clone)]
pub struct PartSlice {
    pub number: u32,
    pub offset: u64,
    pub len: u64,
}

/// What a job does. Slice 2: uploads from memory or disk; downloads land in
/// memory and optionally persist to disk after integrity verification.
/// Slice 3: `UploadLarge` drives the multipart flow — one op per part, a
/// checkpoint between every part, and the started file's receipt kept in
/// job state so resume continues at the next part (T011 hook).
#[derive(Debug, Clone)]
pub enum JobSpec {
    Upload {
        connection_id: ConnectionId,
        bucket_id: String,
        file_name: String,
        content_type: String,
        source: PayloadSource,
        /// Server-acknowledged sha1 must equal sha1(payload) — engine-side
        /// integrity law (T004 verdict): verify on completion, fail loud.
        expected_sha1: Option<String>,
    },
    UploadLarge {
        connection_id: ConnectionId,
        bucket_id: String,
        file_name: String,
        content_type: String,
        source: PayloadSource,
        /// The part plan (≥2 non-empty slices, contiguous, ascending).
        plan: Arc<[PartSlice]>,
        /// Whole-file sha1 as of submit time. The engine re-reads+digests
        /// the source at finish-prep and fails loud on drift: per-part
        /// digests cannot catch a file mutated BETWEEN part reads (parts
        /// re-read per attempt). Large-file server receipts carry no
        /// whole-file digest (`contentSha1 == "none"`) — this is the
        /// caller-side baseline that closes that hole.
        expected_sha1: Option<String>,
    },
    /// Server-side copy (`b2_copy_file`) and, for moves, a follow-up
    /// source-version delete — the rename/move primitive pair (T016, live
    /// verdict 2026-12-06: overwrite = version accumulation, never a
    /// replacement; copies list under `upload` in versions rows). All
    /// identity fields are verbatim wire values; no payload flows.
    CopyMove {
        connection_id: ConnectionId,
        bucket_id: String,
        /// The source VERSION to copy (its file id) — not a name.
        source_file_id: String,
        /// The source key, kept for history rows and the delete leg.
        source_file_name: String,
        /// Destination key (the rename/move target), verbatim.
        dest_file_name: String,
        /// `true` = move (delete the source version after the copy); `false`
        /// = pure copy. A delete failure after a successful copy keeps the
        /// copy — data-loss direction is toward MORE copies (D5 law).
        delete_source: bool,
        /// Cache-listed digest of the source version for integrity (copy
        /// receipts report a REAL sha1 for uploaded sources but `none` for
        /// parts-assembled ones — verified when comparable).
        expected_sha1: Option<String>,
        /// Cache-listed content length of the source version.
        expected_bytes: Option<u64>,
    },
    /// Recycle-bin delete (T028 slice 3, architecture B): park the head
    /// content under `trash/<key>` with a one-call server-side copy, then
    /// delete the ENTIRE original stack (the frozen enqueue walk). The
    /// copy leg is CopyMove's (restart-at-copy — a re-copy accumulates one
    /// extra trash version, benign direction); the delete legs are
    /// DeleteVersions' (absorbed-id shell, strict plan order, never
    /// re-walked). The copy MUST gate every delete — bytes parked first,
    /// originals destroyed after.
    TrashMove {
        connection_id: ConnectionId,
        bucket_id: String,
        /// The head version of the original key (its file id) — copied to
        /// trash. The head row carries the current visible content.
        source_file_id: String,
        /// The ORIGINAL key, verbatim (history + delete-leg truth).
        source_file_name: String,
        /// `trash/<original>` (the [`crate::trash::TRASH_PREFIX`] join,
        /// built at enqueue and kept verbatim).
        dest_file_name: String,
        /// Copy-leg integrity (CopyMove law, verbatim from the walk row).
        expected_sha1: Option<String>,
        expected_bytes: Option<u64>,
        /// FROZEN delete plan for the original key: every version row at
        /// enqueue (head included; hide markers ride along). The confirm
        /// count the user saw; recovery never re-walks.
        targets: Arc<[DeleteTarget]>,
    },
    /// Server-side copy of a source version TOO LARGE for one `b2_copy_file`
    /// call (> 5 GB decimal — the server's own single-call copy ceiling):
    /// a started destination large file, one `b2_copy_part` per planned
    /// slice (no bytes cross the engine), one `b2_finish_large_file`, and —
    /// for moves — the source-version delete LAST (a delete before the
    /// finish is a data-loss ordering and never fires). The slice plan is
    /// frozen at enqueue from the cached row length; the destination keeps
    /// the source's content type. Part receipts are server echoes — the
    /// engine verifies order/duplicates/finish total, never digests (no
    /// bytes were ever held). Progress shares the multipart ledger: parts in
    /// `record.large`, the post-finish delete flag in `record.copy_move`.
    CopyLarge {
        connection_id: ConnectionId,
        bucket_id: String,
        /// The source VERSION to copy (its file id) — not a name.
        source_file_id: String,
        /// The source key, kept for history rows and the delete leg.
        source_file_name: String,
        /// Destination key (the rename/move target), verbatim.
        dest_file_name: String,
        /// Source row's content type — re-declared on the destination's
        /// `b2_start_large_file` (part copies cannot CHANGE it).
        content_type: String,
        /// `true` = move (delete the source version after the finish).
        delete_source: bool,
        /// Frozen slice plan from the cached length (same invariants as the
        /// upload plan: ≥2 non-empty contiguous slices; every slice ≤ the
        /// 5 GB copy ceiling by construction).
        plan: Arc<[PartSlice]>,
        /// Cache-listed bytes of the source — what the plan was built from,
        /// kept for the history row and honest planning errors.
        expected_bytes: u64,
    },
    Download {
        connection_id: ConnectionId,
        /// Metadata for the history row (the history table records the
        /// bucket even though the wire op goes by `file_id` alone).
        bucket_id: String,
        file_id: String,
        file_name: String,
        /// Listing-provided sha1 — compared against the received payload.
        expected_sha1: String,
        /// Persist the verified body to disk after integrity passes
        /// (`None` = memory only — the bytes stay in the receipt).
        destination: Option<std::path::PathBuf>,
    },
    /// Permanent delete of ONE key (T017 slice 3): every version the
    /// enqueue-time versions walk saw — regular versions AND hide
    /// markers (markers are data; leaving one keeps the name hidden) —
    /// deleted one wire call per target, `b2_delete_file_version`. The
    /// target list is FROZEN at enqueue (a truncated walk is refused at
    /// the surface, so `targets` is always the complete stack); the
    /// engine never re-walks (a live re-walk could see versions the
    /// frozen list lacks and leave them behind — a silent half-delete).
    /// Irreversibility law: a re-delete of an already-deleted target is
    /// NOT idempotent-safe to ignore silently — the shell records every
    /// absorbed id and the loader resumes at the FIRST non-absorbed
    /// target (no restart-from-scratch like copies). A `not_found`
    /// receipt for a staged target means the version is already gone
    /// server-side (crash window between a prior process' absorb and its
    /// shell persist, or an external delete) — absorbed honestly, since
    /// the goal state for that id already holds.
    DeleteVersions {
        connection_id: ConnectionId,
        bucket_id: String,
        /// The key being emptied, for history rows.
        key: String,
        /// Frozen delete plan (wire order preserved from the walk).
        targets: Arc<[DeleteTarget]>,
    },
}

impl JobSpec {
    pub fn kind(&self) -> JobKind {
        match self {
            JobSpec::Upload { .. } | JobSpec::UploadLarge { .. } => JobKind::Upload,
            JobSpec::Download { .. } => JobKind::Download,
            JobSpec::CopyMove { delete_source, .. } => {
                if *delete_source {
                    JobKind::Move
                } else {
                    JobKind::Copy
                }
            }
            JobSpec::CopyLarge { delete_source, .. } => {
                if *delete_source {
                    JobKind::Move
                } else {
                    JobKind::Copy
                }
            }
            JobSpec::DeleteVersions { .. } => JobKind::PermDelete,
            JobSpec::TrashMove { .. } => JobKind::TrashMove,
        }
    }

    pub fn connection_id(&self) -> ConnectionId {
        match self {
            JobSpec::Upload { connection_id, .. }
            | JobSpec::UploadLarge { connection_id, .. }
            | JobSpec::Download { connection_id, .. }
            | JobSpec::DeleteVersions { connection_id, .. }
            | JobSpec::CopyMove { connection_id, .. }
            | JobSpec::CopyLarge { connection_id, .. }
            | JobSpec::TrashMove { connection_id, .. } => *connection_id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            JobSpec::Upload { file_name, .. }
            | JobSpec::UploadLarge { file_name, .. }
            | JobSpec::Download { file_name, .. }
            | JobSpec::DeleteVersions { key: file_name, .. }
            | JobSpec::CopyMove {
                source_file_name: file_name,
                ..
            }
            | JobSpec::CopyLarge {
                source_file_name: file_name,
                ..
            }
            | JobSpec::TrashMove {
                source_file_name: file_name,
                ..
            } => file_name,
        }
    }

    pub fn bytes_total(&self) -> u64 {
        match self {
            JobSpec::Upload { source, .. } => source.approx_bytes(),
            // The plan's last slice end is the exact total — planned parts
            // sum to the content length by construction.
            JobSpec::UploadLarge { plan, .. } => plan.last().map(|s| s.offset + s.len).unwrap_or(0),
            JobSpec::Download { .. } => 0, // unknown until the receipt reports
            // Copies/moves are server-side; the size is the source's cache
            // length (None = unknown until the receipt reports).
            JobSpec::CopyMove { expected_bytes, .. } => expected_bytes.unwrap_or(0),
            // A sliced copy's plan total IS the exact source length by
            // construction (same law as the upload plan).
            JobSpec::CopyLarge { plan, .. } => plan.last().map(|s| s.offset + s.len).unwrap_or(0),
            // The plan is the freeze of a complete walk: the sum of its
            // targets' lengths IS the amount of stored data this job
            // removes (markers carry 0).
            JobSpec::DeleteVersions { targets, .. } => targets.iter().map(|t| t.bytes).sum(),
            // Trash: the copy leg moves the head bytes; the delete legs
            // remove everything ELSE in the stack (the head version is
            // counted once — its copy — never twice; the head delete's
            // bytes are the same bytes, deleted where they were copied
            // to). This keeps progress bytes_done == bytes_total exact.
            JobSpec::TrashMove {
                source_file_id,
                expected_bytes,
                targets,
                ..
            } => {
                expected_bytes.unwrap_or(0)
                    + targets
                        .iter()
                        .filter(|t| t.file_id != *source_file_id)
                        .map(|t| t.bytes)
                        .sum::<u64>()
            }
        }
    }
}

/// Lifecycle states (task-file law: queued/running/paused/cancelling/done/
/// failed, plus `pausing` — the in-flight checkpoint arrival state).
///
/// Results are carried by `JobOutcome` on the snapshot, NOT by states: a
/// cancelled job settles into `Done` with `outcome = Cancelled`, matching
/// the six-state law in the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Pausing,
    Paused,
    Cancelling,
    Done,
    Failed,
}

impl JobState {
    /// Legal transitions:
    ///
    /// ```text
    /// Queued   → Running | Pausing | Cancelling
    /// Running  → Pausing | Cancelling | Done | Failed
    /// Pausing  → Paused | Cancelling | Done | Failed
    /// Paused   → Queued | Cancelling | Failed
    /// Cancelling → Done
    /// Failed   → Queued            (explicit requeue)
    /// Done     → ∅                 (terminal)
    /// ```
    pub fn can_transition_to(self, to: JobState) -> bool {
        use JobState::*;
        matches!(
            (self, to),
            (Queued, Running)
                | (Queued, Pausing)
                | (Queued, Cancelling)
                | (Running, Pausing)
                | (Running, Cancelling)
                | (Running, Done)
                | (Running, Failed)
                | (Pausing, Paused)
                | (Pausing, Cancelling)
                | (Pausing, Done)
                | (Pausing, Failed)
                | (Paused, Queued)
                | (Paused, Cancelling)
                | (Paused, Failed)
                | (Cancelling, Done)
                | (Failed, Queued)
        )
    }

    /// `Done` is the only final state; `Failed` is settled-but-requeueable.
    pub fn is_final(self) -> bool {
        matches!(self, JobState::Done)
    }

    /// The engine's wait helper considers `Failed` terminal too (the task
    /// will not progress without explicit requeue).
    pub fn is_settled(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    Completed,
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct JobSnapshot {
    pub id: JobId,
    pub kind: JobKind,
    pub connection_id: ConnectionId,
    pub name: String,
    pub state: JobState,
    pub outcome: Option<JobOutcome>,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub attempts: u32,
}

impl JobSnapshot {
    /// True when the job settled as Failed with `needle` in the error text —
    /// the loud-failure assertion helper for callers (tests bridge-side too).
    pub fn has_failed_with(&self, needle: &str) -> bool {
        matches!(&self.outcome, Some(JobOutcome::Failed(err)) if err.contains(needle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_legal_transitions() {
        let legal = [
            (JobState::Queued, JobState::Running),
            (JobState::Queued, JobState::Pausing),
            (JobState::Queued, JobState::Cancelling),
            (JobState::Running, JobState::Pausing),
            (JobState::Running, JobState::Cancelling),
            (JobState::Running, JobState::Done),
            (JobState::Running, JobState::Failed),
            (JobState::Pausing, JobState::Paused),
            (JobState::Pausing, JobState::Cancelling),
            (JobState::Pausing, JobState::Done),
            (JobState::Pausing, JobState::Failed),
            (JobState::Paused, JobState::Queued),
            (JobState::Paused, JobState::Cancelling),
            (JobState::Cancelling, JobState::Done),
            (JobState::Failed, JobState::Queued),
        ];
        for (from, to) in legal {
            assert!(
                from.can_transition_to(to),
                "{from:?} → {to:?} must be legal"
            );
        }
    }

    #[test]
    fn state_machine_illegal_transitions() {
        let illegal = [
            (JobState::Queued, JobState::Done),
            (JobState::Queued, JobState::Paused),
            (JobState::Queued, JobState::Failed),
            (JobState::Running, JobState::Queued),
            (JobState::Running, JobState::Paused),
            (JobState::Pausing, JobState::Queued),
            (JobState::Pausing, JobState::Running),
            (JobState::Paused, JobState::Running),
            (JobState::Paused, JobState::Done),
            (JobState::Cancelling, JobState::Running),
            (JobState::Cancelling, JobState::Failed),
            (JobState::Cancelling, JobState::Paused),
            (JobState::Failed, JobState::Running),
            (JobState::Done, JobState::Queued),
        ];
        for (from, to) in illegal {
            assert!(
                !from.can_transition_to(to),
                "{from:?} → {to:?} must be illegal"
            );
        }
    }

    #[test]
    fn terminal_notions_split() {
        assert!(JobState::Done.is_final());
        assert!(!JobState::Failed.is_final());
        assert!(JobState::Failed.is_settled());
        assert!(!JobState::Paused.is_settled());
    }
}
