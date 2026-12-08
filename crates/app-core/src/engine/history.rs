//! Settled-job history (T010 slice 4) — the seam between the engine and
//! the T006 `transfer_history` table.
//!
//! Laws:
//! 1. **Engine-side decoupling.** The engine knows [`TransferHistory`] +
//!    [`TransferSummary`] only; converting to the db row is the sink's
//!    job. Tests inject fakes; the singleton wires [`DbHistory`].
//! 2. **Final states only.** A row is written when a job settles Done
//!    (Completed) or Failed, or Cancelling → Done — never for Paused or
//!    in-flight checkpoints (T011 owns those tables).
//! 3. **Advisory, never blocking.** History failures are logged, never
//!    propagated into the engine: a settled transfer must not be
//!    re-litigated by a bookkeeping write.

use super::job::{JobOutcome, JobSpec, PayloadSource};

/// The settled record of one job — engine-neutral shape of a
/// `transfer_history` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferSummary {
    pub job_id: u64,
    /// `"upload"` or `"download"` (the db column: free text, but these are
    /// the two engine kinds).
    pub kind: String,
    pub bucket_id: String,
    pub remote_key: String,
    /// Source (uploads) or destination (downloads) path — `""` when the
    /// payload rode memory only.
    pub local_path: String,
    /// Planned total (spec bytes). The ledger's `bytes_done` differs on
    /// partial work; history carries what was attempted. DOWNLOADS carry
    /// the RECEIVED size at settle — a planned download total doesn't
    /// exist (receipt-reported law).
    pub total_bytes: u64,
    /// `"completed"`, `"cancelled"` or `"failed"`.
    pub outcome: String,
    /// Failure text — only `"failed"` rows carry a message.
    pub error: Option<String>,
}

/// Engine → history seam. `Sync + Send` so the sink can live behind the
/// engine's `Arc` and outlast individual pump tasks.
pub trait TransferHistory: Send + Sync + 'static {
    fn record(&self, summary: &TransferSummary);

    /// Highest job id this sink has already recorded (a settled history
    /// row). Recovery lifts the id ceiling to it so fresh enqueues can
    /// NEVER mint an id that collides with a settled row's id — a later
    /// settle would upsert-over the old row (T016 slice 3: the batch
    /// registry re-enqueues killed children, whose fresh ids must not
    /// splice over settled siblings). `None` = unknown; hostless sinks
    /// keep the ledger-only ceiling.
    fn max_seen_job_id(&self) -> Option<u64> {
        None
    }
}

/// The default sink: history writes go nowhere (tests, examples, hostless
/// engines).
pub struct NoopHistory;

impl TransferHistory for NoopHistory {
    fn record(&self, _summary: &TransferSummary) {}
}

/// History sink over the shared app database ([`crate::db::shared_db`]) —
/// the singleton engine's sink. Best-effort by law: a failed write logs to
/// stderr and is dropped, it never re-litigates a settled transfer.
///
/// T030 (usage ledger) rides THIS sink on purpose: `record` reaches every
/// settled job with the db in hand, so the daily-usage upsert happens
/// inside the settle transaction (gated on `outcome == "completed"`, lane
/// mapped from `kind`) — no engine change, no new sink trait, no extra
/// call site to forget. The engine stays usage-blind; the db layer owns
/// the day math.
pub struct DbHistory;

impl TransferHistory for DbHistory {
    fn record(&self, summary: &TransferSummary) {
        let row = crate::db::HistoryRecord {
            job_id: summary.job_id,
            kind: summary.kind.clone(),
            bucket_id: summary.bucket_id.clone(),
            remote_key: summary.remote_key.clone(),
            local_path: summary.local_path.clone(),
            total_bytes: summary.total_bytes,
            outcome: summary.outcome.clone(),
            error: summary.error.clone(),
        };
        if let Err(e) = crate::db::shared_db().with(|db| db.record_history(&row)) {
            eprintln!(
                "history write failed for job {} ({} {}): {e}",
                summary.job_id, summary.kind, summary.outcome
            );
        }
    }

    fn max_seen_job_id(&self) -> Option<u64> {
        // Best-effort by law: a broken db just keeps the ledger ceiling.
        crate::db::shared_db()
            .with(|db| db.max_history_job_id())
            .unwrap_or(None)
    }
}

/// Build the summary of a settled job. `job_id` and the outcome come from
/// the engine's record; everything else from the spec. `bytes_settled` is
/// the engine's `bytes_done` at settle time — for a download that is the
/// RECEIVED size (the only size truth a download ever has; planned total
/// is 0 by law). 0 outside a settle context.
pub fn summary_of(
    spec: &JobSpec,
    job_id: u64,
    outcome: &JobOutcome,
    bytes_settled: u64,
) -> TransferSummary {
    let (kind, bucket_id, remote_key, local_path, total_bytes) = match spec {
        JobSpec::Upload {
            bucket_id,
            file_name,
            source,
            ..
        } => (
            "upload",
            bucket_id.clone(),
            file_name.clone(),
            source_path(source),
            source.approx_bytes(),
        ),
        JobSpec::UploadLarge {
            bucket_id,
            file_name,
            source,
            plan,
            ..
        } => (
            "upload",
            bucket_id.clone(),
            file_name.clone(),
            source_path(source),
            plan.last().map(|s| s.offset + s.len).unwrap_or(0),
        ),
        // Downloads' planned total is unknown until the receipt reports
        // (`bytes_total() == 0` law). The settle carries the truth: the
        // Downloaded receipt's size lands in the engine's bytes_done, so
        // history keeps the RECEIVED size — a completed pull must COUNT.
        // (T030 live-leg finding 2026-12-08: a real settled pull carried
        // total_bytes 0 forever; 0 was "unknown", never truth.)
        JobSpec::Download {
            bucket_id,
            file_name,
            destination,
            ..
        } => (
            "download",
            bucket_id.clone(),
            file_name.clone(),
            destination
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            bytes_settled.max(spec.bytes_total()),
        ),
        // History key for copies/moves: the DESTINATION key (what the user
        // ends up with); local_path carries it too (server-side, no file).
        JobSpec::CopyMove {
            bucket_id,
            dest_file_name,
            ..
        } => (
            "copy_move",
            bucket_id.clone(),
            dest_file_name.clone(),
            dest_file_name.clone(),
            spec.bytes_total(),
        ),
        // Sliced copies rename server-side like CopyMove: the destination
        // key is the history key; the total is the exact plan sum.
        JobSpec::CopyLarge {
            bucket_id,
            dest_file_name,
            plan,
            ..
        } => (
            "copy_large",
            bucket_id.clone(),
            dest_file_name.clone(),
            dest_file_name.clone(),
            plan.last().map(|s| s.offset + s.len).unwrap_or(0),
        ),
        // History row for a permanent delete: the emptied key in the key
        // column; the bytes are the frozen plan's budget — the amount of
        // stored data the job is set to remove (T017 slice 3).
        JobSpec::DeleteVersions { bucket_id, key, .. } => (
            "perm_delete",
            bucket_id.clone(),
            key.clone(),
            String::new(),
            spec.bytes_total(),
        ),
        // Trash delete: the row REMEMBERS the original key (what the user
        // deleted) while local_path mirrors trash/<key> (where it parked).
        // Bytes: the copy leg + the non-head delete legs (see bytes_total).
        JobSpec::TrashMove {
            bucket_id,
            source_file_name,
            dest_file_name,
            ..
        } => (
            "trash_delete",
            bucket_id.clone(),
            source_file_name.clone(),
            dest_file_name.clone(),
            spec.bytes_total(),
        ),
    };
    let (outcome, error) = match outcome {
        JobOutcome::Completed => ("completed", None),
        JobOutcome::Cancelled => ("cancelled", None),
        JobOutcome::Failed(err) => ("failed", Some(err.clone())),
    };
    TransferSummary {
        job_id,
        kind: kind.to_string(),
        bucket_id,
        remote_key,
        local_path,
        total_bytes,
        outcome: outcome.to_string(),
        error,
    }
}

fn source_path(source: &PayloadSource) -> String {
    match source {
        PayloadSource::File(path) => path.to_string_lossy().into_owned(),
        PayloadSource::Memory(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::job::PartSlice;

    #[test]
    fn upload_summary_maps_the_exact_row_shape() {
        let spec = JobSpec::Upload {
            connection_id: 7u64,
            bucket_id: "b-1".into(),
            file_name: "notes.txt".into(),
            content_type: "text/plain".into(),
            source: PayloadSource::File("/tmp/notes.txt".into()),
            expected_sha1: None,
        };
        let sum = summary_of(&spec, 42, &JobOutcome::Completed, 0);
        assert_eq!(sum.job_id, 42);
        assert_eq!(sum.kind, "upload");
        assert_eq!(sum.bucket_id, "b-1");
        assert_eq!(sum.remote_key, "notes.txt");
        assert_eq!(sum.local_path, "/tmp/notes.txt");
        assert_eq!(sum.outcome, "completed");
        assert_eq!(sum.error, None);
    }

    #[test]
    fn failed_download_summary_carries_the_error_and_memory_is_an_empty_path() {
        let spec = JobSpec::Download {
            connection_id: 1u64,
            bucket_id: "b-2".into(),
            file_id: "4_f1".into(),
            file_name: "movie.mkv".into(),
            expected_sha1: "abc".into(),
            destination: None,
        };
        let sum = summary_of(&spec, 3, &JobOutcome::Failed("drift".into()), 0);
        assert_eq!(sum.kind, "download");
        assert_eq!(sum.bucket_id, "b-2");
        assert_eq!(sum.remote_key, "movie.mkv");
        assert_eq!(sum.local_path, "");
        assert_eq!(sum.total_bytes, 0); // downloads are planned unknown
        assert_eq!(sum.outcome, "failed");
        assert_eq!(sum.error, Some("drift".into()));
    }

    #[test]
    fn completed_download_carries_the_received_size() {
        // T030 live-leg finding: a real settled pull recorded total_bytes 0
        // forever. The settle's bytes_done IS the received-size truth — the
        // download lane of the usage ledger counts through this value.
        let spec = JobSpec::Download {
            connection_id: 1u64,
            bucket_id: "b-2".into(),
            file_id: "4_f1".into(),
            file_name: "movie.mkv".into(),
            expected_sha1: "abc".into(),
            destination: Some("/tmp/movie.mkv".into()),
        };
        let sum = summary_of(&spec, 7, &JobOutcome::Completed, 10_142);
        assert_eq!(sum.kind, "download");
        assert_eq!(sum.local_path, "/tmp/movie.mkv");
        assert_eq!(sum.total_bytes, 10_142);
        assert_eq!(sum.outcome, "completed");
        // No settled count available keeps the old honesty: 0, never a guess.
        let zero = summary_of(&spec, 7, &JobOutcome::Completed, 0);
        assert_eq!(zero.total_bytes, 0);
    }

    #[test]
    fn large_upload_total_is_the_plan_sum_and_cancelled_maps_clean() {
        let spec = JobSpec::UploadLarge {
            connection_id: 2u64,
            bucket_id: "b-3".into(),
            file_name: "big.bin".into(),
            content_type: "application/octet-stream".into(),
            source: PayloadSource::File("/tmp/big.bin".into()),
            plan: vec![
                PartSlice {
                    number: 1,
                    offset: 0,
                    len: 10,
                },
                PartSlice {
                    number: 2,
                    offset: 10,
                    len: 5,
                },
            ]
            .into(),
            expected_sha1: None,
        };
        let sum = summary_of(&spec, 9, &JobOutcome::Cancelled, 0);
        assert_eq!(sum.total_bytes, 15);
        assert_eq!(sum.outcome, "cancelled");
        assert_eq!(sum.error, None);
    }
}
