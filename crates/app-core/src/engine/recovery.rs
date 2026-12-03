//! Recovery scan (T011): rebuild unfinished jobs purely from the sink.
//!
//! Law: zero in-memory assumption. The engine is constructed EMPTY, then
//! the scan walks the ledger rows, rehydrates specs + multipart progress
//! from the durable shells, and lands unfinished work as **Paused** jobs
//! (task-less; an explicit resume finishes them). Unresumable work —
//! memory payloads, corrupt/missing shells, retired payload versions —
//! settles `failed` loud: history row + both rows cleared, plus a
//! best-effort server-side cancel when a half-built wire file existed.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::history::TransferSummary;

use super::checkpoint::{
    CHECKPOINT_PAYLOAD_VERSION, CheckpointPayload, CheckpointSink, LoadedLedger, PersistedSpec,
};
use super::core::{EngineHandle, JobRecord, LargeJobProgress};
use super::events::TransferEvent;
use super::executor::TransferOp;
use super::job::{JobSpec, JobState, PartSlice};

/// What the scan decided for one ledger row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryAction {
    /// Unfinished work rehydrated as a Paused job; resumable.
    ResumedAsPaused,
    /// Not resumable — ledger cleared, history row written with `reason`.
    Interrupted { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryOutcome {
    pub job_id: u64,
    pub action: RecoveryAction,
}

pub(crate) fn recover<E: super::executor::TransferOpExecutor>(
    handle: &EngineHandle<E>,
    checkpoints: Arc<dyn CheckpointSink>,
) -> Vec<RecoveryOutcome> {
    let loaded = match checkpoints.load_all() {
        Ok(rows) => rows,
        Err(err) => {
            eprintln!("recovery: checkpoint scan failed loud: {err}");
            return Vec::new();
        }
    };
    let outcomes: Vec<RecoveryOutcome> = loaded
        .iter()
        .map(|ledger| recover_one(handle, &checkpoints, ledger))
        .collect();
    // Job-id continuity: recovered jobs keep their ledger ids; fresh
    // enqueues mint above the recovery ceiling (history rows are keyed by
    // job_id — reuse would splice old rows into new runs).
    let ceiling = {
        let jobs = handle.inner.jobs.lock().expect("engine: jobs lock");
        jobs.keys().copied().max().unwrap_or(0)
    };
    handle.inner.seq.store(ceiling, Ordering::SeqCst);
    outcomes
}

fn recover_one<E: super::executor::TransferOpExecutor>(
    handle: &EngineHandle<E>,
    checkpoints: &Arc<dyn CheckpointSink>,
    ledger: &LoadedLedger,
) -> RecoveryOutcome {
    let job_id = ledger.record.job_id;
    let interrupt = |reason: String| -> RecoveryOutcome {
        // History row from the LEDGER fields (no spec needed — the row
        // already carries kind/bucket/key/path/total), both rows cleared.
        handle.inner.history.record(&TransferSummary {
            job_id,
            kind: ledger.record.kind.clone(),
            bucket_id: ledger.record.bucket_id.clone(),
            remote_key: ledger.record.remote_key.clone(),
            local_path: ledger.record.local_path.clone(),
            total_bytes: ledger.record.total_bytes,
            outcome: "failed".to_owned(),
            error: Some(reason.clone()),
        });
        checkpoints.clear(job_id);
        // Half-built wire files get the plan-§9 best-effort cancel (spawned
        // — recovery itself stays sync). A failed cancel keeps the ledger
        // cleared; slice 2's reconcile sweep re-finds orphans.
        if let Some(payload) = ledger
            .payload_json
            .as_ref()
            .and_then(|json| CheckpointPayload::from_json(json).ok())
        {
            let file_id = payload
                .large
                .as_ref()
                .and_then(|l| l.file_id.clone())
                .filter(|_| matches!(payload.spec, PersistedSpec::UploadLarge { .. }));
            if let Some(file_id) = file_id {
                let executor = Arc::clone(&handle.inner.executor);
                let connection_id = persisted_connection_id(&payload);
                tokio::spawn(async move {
                    let _ = executor
                        .execute(
                            TransferOp::CancelUpload {
                                connection_id,
                                file_id,
                            },
                            super::executor::ProgressReporter::new(Arc::new(|_| {})),
                        )
                        .await;
                });
            }
        }
        eprintln!("recovery: job {job_id} interrupted: {reason}");
        RecoveryOutcome {
            job_id,
            action: RecoveryAction::Interrupted { reason },
        }
    };

    let Some(payload_json) = ledger.payload_json.as_ref() else {
        return interrupt("ledger row has no checkpoint shell (corrupt persistence)".to_owned());
    };
    let payload = match CheckpointPayload::from_json(payload_json) {
        Ok(payload) => payload,
        Err(err) => {
            let reason = format!("checkpoint shell does not parse: {err}");
            return interrupt(reason);
        }
    };
    if payload.payload_version != CHECKPOINT_PAYLOAD_VERSION {
        let reason = format!(
            "checkpoint shell version {} unsupported (current {CHECKPOINT_PAYLOAD_VERSION}); not guessing",
            payload.payload_version
        );
        return interrupt(reason);
    }
    if !ledger_matches_shell(&ledger.record.kind, &payload) {
        return interrupt("ledger row and checkpoint shell disagree on the job kind".to_owned());
    }

    let spec = match super::checkpoint::spec_from_persisted(&payload.spec) {
        Ok(spec) => spec,
        Err(reason) => return interrupt(reason),
    };

    // A resumed multipart continues AT the next part; progress rebuilds from
    // the shell. One-shot jobs stay task-less re-runs (claim recycles bytes).
    let large = match (&payload.spec, &payload.large) {
        (PersistedSpec::UploadLarge { .. }, Some(persisted)) => Some(persisted.to_progress()),
        (PersistedSpec::UploadLarge { .. }, None) => Some(LargeJobProgress::default()),
        _ => None,
    };

    // Display bytes: completed parts' plan bytes (multipart), else 0 — the
    // claim's byte reset covers the fresh-run path.
    let bytes_done = multipart_bytes_done(&spec, large.as_ref());
    {
        let mut jobs = handle.inner.jobs.lock().expect("engine: jobs lock");
        jobs.insert(
            job_id,
            JobRecord {
                spec,
                state: JobState::Paused,
                outcome: None,
                bytes_done,
                attempts: 0,
                large,
                owned: false,
            },
        );
    }
    // Publish the Queued → Paused leg (mirrors a killed claim's view).
    handle
        .inner
        .events
        .publish(Arc::new(TransferEvent::StateChanged {
            job_id,
            from: JobState::Queued,
            to: JobState::Paused,
        }));
    handle
        .inner
        .events
        .publish(Arc::new(TransferEvent::Progress {
            job_id,
            bytes_done,
            bytes_total: multipart_bytes_total(&payload),
        }));
    RecoveryOutcome {
        job_id,
        action: RecoveryAction::ResumedAsPaused,
    }
}

fn ledger_matches_shell(kind: &str, payload: &CheckpointPayload) -> bool {
    let shell_kind = match payload.spec {
        PersistedSpec::Upload { .. } => "upload",
        PersistedSpec::UploadLarge { .. } => "upload_large",
        PersistedSpec::Download { .. } => "download",
    };
    if kind != shell_kind {
        return false;
    }
    // Multipart shell always carries progress; one-shot never does.
    matches!(
        (payload.large.is_some(), shell_kind),
        (true, "upload_large") | (false, "upload") | (false, "download")
    )
}

fn multipart_bytes_done(spec: &JobSpec, large: Option<&LargeJobProgress>) -> u64 {
    let (JobSpec::UploadLarge { plan, .. }, Some(large)) = (spec, large) else {
        return 0;
    };
    plan.iter()
        .filter(|slice| large.completed.iter().any(|(n, _)| *n == slice.number))
        .map(|slice| slice.len)
        .sum()
}

fn multipart_bytes_total(payload: &CheckpointPayload) -> u64 {
    match (&payload.spec, &payload.large) {
        (PersistedSpec::UploadLarge { plan, .. }, Some(_)) => {
            into_parts(plan).iter().map(|p| p.len).sum()
        }
        (PersistedSpec::Upload { .. } | PersistedSpec::Download { .. }, _) => 0,
        (PersistedSpec::UploadLarge { .. }, None) => 0,
    }
}

fn into_parts(plan: &[super::checkpoint::PersistedPart]) -> Vec<PartSlice> {
    plan.iter()
        .map(|p| PartSlice {
            number: p.number,
            offset: p.offset,
            len: p.len,
        })
        .collect()
}

fn persisted_connection_id(payload: &CheckpointPayload) -> u64 {
    match &payload.spec {
        PersistedSpec::Upload { connection_id, .. }
        | PersistedSpec::UploadLarge { connection_id, .. }
        | PersistedSpec::Download { connection_id, .. } => *connection_id,
    }
}
