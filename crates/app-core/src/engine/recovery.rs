//! Recovery scan (T011): rebuild unfinished jobs purely from the sink.
//!
//! Law: zero in-memory assumption. The engine is constructed EMPTY, then
//! the scan walks the ledger rows, rehydrates specs + multipart progress
//! from the durable shells, and lands unfinished work as **Paused** jobs
//! (task-less; an explicit resume finishes them). Unresumable work —
//! memory payloads, corrupt/missing shells, retired payload versions —
//! settles `failed` loud: history row + both rows cleared.
//!
//! T011 slice 2 — bucket reconciliation. Recovery cannot reconcile server
//! state: no session exists at boot (connections attach lazily). The scan
//! instead records **reconcile targets** — per bucket, the file ids shells
//! claim are half-built on the wire — and [`reconcile_pending`] (kicked at
//! `attach_session`) sweeps each target through the freshly attached
//! session:
//! - a still-Paused job whose file id the bucket no longer lists settles
//!   **failed loud** (server state gone; requeue starts fresh),
//! - orphans — listed file ids no live job owns — get a best-effort
//!   server-side cancel through the fresh session (the stale persisted
//!   connection id cannot address the wire after a process death; the
//!   interrupt path spawns nothing).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::history::TransferSummary;

use super::checkpoint::{
    CHECKPOINT_PAYLOAD_VERSION, CheckpointPayload, CheckpointSink, LoadedLedger, PersistedSpec,
};
use super::core::{
    CopyMoveProgress, DeleteVersionsProgress, EngineHandle, EngineInner, JobRecord,
    LargeJobProgress,
};
use super::events::TransferEvent;
use super::executor::{OpReceipt, ProgressReporter, TransferOp};
use super::job::{ConnectionId, JobSpec, JobState, PartSlice};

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

/// One bucket-level reconcile target parked by the scan: shells claiming
/// half-built wire state `(job_id, file_id)` in this bucket. The sweep
/// decides per claim — the ledger job is live (Paused) and its file id is
/// unlisted → fail loud; the id is listed and unowned → orphan cancel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingReconcile {
    bucket_id: String,
    checks: Vec<(u64, String)>,
}

/// Scan-collected reconcile targets (T011 slice 2), parked until a live
/// session attaches. Empty on every engine boot without recovery work.
#[derive(Debug, Default)]
pub(super) struct RecoveryReconcile {
    pending: Vec<PendingReconcile>,
}

impl RecoveryReconcile {
    fn collect(&mut self, seeds: Vec<(String, u64, String)>) {
        let mut grouped: HashMap<String, Vec<(u64, String)>> = HashMap::new();
        for (bucket_id, job_id, file_id) in seeds {
            grouped
                .entry(bucket_id)
                .or_default()
                .push((job_id, file_id));
        }
        self.pending.extend(
            grouped
                .into_iter()
                .map(|(bucket_id, checks)| PendingReconcile { bucket_id, checks }),
        );
    }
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
    let mut seeds = Vec::new();
    let outcomes: Vec<RecoveryOutcome> = loaded
        .iter()
        .map(|ledger| {
            let (outcome, seed) = recover_one(handle, &checkpoints, ledger);
            if let Some(seed) = seed {
                seeds.push(seed);
            }
            outcome
        })
        .collect();
    handle
        .inner
        .recovery_reconcile
        .lock()
        .expect("engine: reconcile lock")
        .collect(seeds);
    // Job-id continuity: recovered jobs keep their ledger ids; fresh
    // enqueues mint above the recovery ceiling (history rows are keyed by
    // job_id — reuse would splice old rows into new runs). The ceiling
    // also lifts above every SETTLED id the history sink knows: registry
    // repair re-enqueues killed children, whose fresh ids must clear both
    // the live map and settled history.
    let ceiling = {
        let jobs = handle.inner.jobs.lock().expect("engine: jobs lock");
        let live = jobs.keys().copied().max().unwrap_or(0);
        let settled = handle.inner.history.max_seen_job_id().unwrap_or(0);
        live.max(settled)
    };
    handle.inner.seq.store(ceiling, Ordering::SeqCst);
    outcomes
}

fn recover_one<E: super::executor::TransferOpExecutor>(
    handle: &EngineHandle<E>,
    checkpoints: &Arc<dyn CheckpointSink>,
    ledger: &LoadedLedger,
) -> (RecoveryOutcome, Option<(String, u64, String)>) {
    let job_id = ledger.record.job_id;
    // Reconcile seed from a parsed shell: an UploadLarge row whose shell
    // carries a file id claims half-built wire state in the ledger's bucket.
    // Resumable AND interrupted rows both seed it — interrupted rows' ids
    // belong to reaped jobs; the sweep cancels them as orphans through a
    // FRESH session id (a persisted connection id cannot address the wire
    // after a process death, so the interrupt path spawns no cancel).
    let seed = |payload: Option<&CheckpointPayload>| -> Option<(String, u64, String)> {
        let payload = payload?;
        let file_id = payload
            .large
            .as_ref()
            .and_then(|l| l.file_id.clone())
            .filter(|_| {
                matches!(
                    payload.spec,
                    PersistedSpec::UploadLarge { .. } | PersistedSpec::CopyLarge { .. }
                )
            })?;
        Some((ledger.record.bucket_id.clone(), job_id, file_id))
    };
    let interrupt = |reason: String,
                     payload: Option<&CheckpointPayload>|
     -> (RecoveryOutcome, Option<(String, u64, String)>) {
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
        eprintln!("recovery: job {job_id} interrupted: {reason}");
        (
            RecoveryOutcome {
                job_id,
                action: RecoveryAction::Interrupted { reason },
            },
            seed(payload),
        )
    };

    let Some(payload_json) = ledger.payload_json.as_ref() else {
        return interrupt(
            "ledger row has no checkpoint shell (corrupt persistence)".to_owned(),
            None,
        );
    };
    let payload = match CheckpointPayload::from_json(payload_json) {
        Ok(payload) => payload,
        Err(err) => {
            let reason = format!("checkpoint shell does not parse: {err}");
            return interrupt(reason, None);
        }
    };
    if payload.payload_version != CHECKPOINT_PAYLOAD_VERSION {
        let reason = format!(
            "checkpoint shell version {} unsupported (current {CHECKPOINT_PAYLOAD_VERSION}); not guessing",
            payload.payload_version
        );
        return interrupt(reason, Some(&payload));
    }
    if !ledger_matches_shell(&ledger.record.kind, &payload) {
        return interrupt(
            "ledger row and checkpoint shell disagree on the job kind".to_owned(),
            Some(&payload),
        );
    }

    let spec = match super::checkpoint::spec_from_persisted(&payload.spec) {
        Ok(spec) => spec,
        Err(reason) => return interrupt(reason, Some(&payload)),
    };

    // A resumed multipart continues AT the next part; progress rebuilds from
    // the shell. One-shot jobs stay task-less re-runs (claim recycles bytes).
    let large = match (&payload.spec, &payload.large) {
        (PersistedSpec::UploadLarge { .. } | PersistedSpec::CopyLarge { .. }, Some(persisted)) => {
            Some(persisted.to_progress())
        }
        (PersistedSpec::UploadLarge { .. } | PersistedSpec::CopyLarge { .. }, None) => {
            Some(LargeJobProgress::default())
        }
        _ => None,
    };
    // A resumed perm-delete continues AT the first non-absorbed target —
    // the shell IS the resume point (T017 slice-3 irreversibility law: no
    // restart-at-scratch, unlike the copy's benign re-copy). The shell is
    // always present for a DeleteVersions row (initial persist lands it).
    let delete_progress = match (&payload.spec, &payload.delete) {
        (PersistedSpec::DeleteVersions { .. }, Some(persisted)) => Some(persisted.to_progress()),
        (PersistedSpec::DeleteVersions { .. }, None) => Some(DeleteVersionsProgress::default()),
        // Trash rides the same frozen shell (head included in the plan).
        (PersistedSpec::TrashMove { .. }, Some(persisted)) => Some(persisted.to_progress()),
        (PersistedSpec::TrashMove { .. }, None) => Some(DeleteVersionsProgress::default()),
        _ => None,
    };

    // Display bytes: completed parts' plan bytes (multipart), else 0 — the
    // claim's byte reset covers the fresh-run path.
    let bytes_done = multipart_bytes_done(&spec, large.as_ref());
    // Recovered copy/move jobs restart at the copy leg — the re-copy
    // accumulates one extra version (the benign direction per the D5
    // accumulation law); source delete is re-derived.
    //
    // CopyLarge is the exception that proves the family split: its multipart
    // COPY state rides the same shell as uploads (resume at the first
    // non-absorbed slice — a re-START would re-copy every completed part),
    // and the post-finish delete flag rides `copy_large` when persisted.
    let copy_move = if matches!(spec, JobSpec::CopyMove { .. } | JobSpec::TrashMove { .. }) {
        // Trash restarts at the copy too (park-then-destroy: the trash
        // copy must stand before any tail delete re-runs), so the gate
        // flag is reset and the deletes continue from the frozen shell.
        Some(CopyMoveProgress::default())
    } else if let JobSpec::CopyLarge { .. } = spec {
        Some(CopyMoveProgress {
            copied: false,
            deleted: payload
                .copy_large
                .as_ref()
                .map(|c| c.deleted)
                .unwrap_or(false),
        })
    } else {
        None
    };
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
                copy_move,
                delete_versions: delete_progress,
                owned: false,
                bytes_total_override: 0,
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
    (
        RecoveryOutcome {
            job_id,
            action: RecoveryAction::ResumedAsPaused,
        },
        seed(Some(&payload)),
    )
}

/// T011 slice 2 — sweep ALL pending reconcile targets through one freshly
/// attached session. A target whose listing fails stays pending (the next
/// attach retries — the user may first reconnect an unrelated bucket); a
/// target that lists is consumed even when individual cancels fail
/// (best-effort law). Raced attaches each pop distinct targets.
pub(super) async fn reconcile_pending<E: super::executor::TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    connection_id: ConnectionId,
) {
    let noop = ProgressReporter::new(Arc::new(|_| {}));
    loop {
        let Some(PendingReconcile { bucket_id, checks }) = inner
            .recovery_reconcile
            .lock()
            .expect("engine: reconcile lock")
            .pending
            .pop()
        else {
            return;
        };
        let op = TransferOp::ListUnfinishedFiles {
            connection_id,
            bucket_id: bucket_id.clone(),
        };
        let Ok(receipt) = inner.executor.execute(op, noop.clone()).await else {
            eprintln!(
                "recovery reconcile: bucket {bucket_id} listing failed — target stays pending for the next attach"
            );
            put_back(inner, bucket_id, checks);
            return;
        };
        let OpReceipt::UnfinishedListed { files } = receipt else {
            // Executor contract violation — put the target back and stop.
            eprintln!(
                "recovery reconcile: executor answered a non-listing receipt for {bucket_id}"
            );
            put_back(inner, bucket_id, checks);
            return;
        };
        let listed: HashSet<String> = files.iter().map(|f| f.file_id.clone()).collect();

        // 1) Dead-file claims: still-Paused shells whose file id the bucket
        //    no longer lists settle failed loud — server state gone.
        for (job_id, file_id) in &checks {
            if !listed.contains(file_id) {
                let reason = format!(
                    "server state gone: the bucket no longer lists unfinished file {file_id} (recovery scan claimed it)"
                );
                super::core::finish_paused_reconcile(inner, *job_id, file_id, reason);
            }
        }

        // 2) Orphans: listed file ids no live job owns — best-effort cancel
        //    through the fresh session. Any live shell's id (resumed,
        //    running, finished-waiting) is owned; cancelling one would kill
        //    real work.
        let owned: HashSet<String> = {
            let jobs = inner.jobs.lock().expect("engine: jobs lock");
            jobs.values()
                .filter_map(|record| record.large.as_ref().and_then(|l| l.file_id.clone()))
                .collect()
        };
        for file in &files {
            if owned.contains(&file.file_id) {
                continue;
            }
            let result = inner
                .executor
                .execute(
                    TransferOp::CancelUpload {
                        connection_id,
                        file_id: file.file_id.clone(),
                    },
                    noop.clone(),
                )
                .await;
            match result {
                Ok(_) => eprintln!(
                    "recovery reconcile: orphan half-built file {} cancelled (bucket {bucket_id})",
                    file.file_id
                ),
                Err(err) => eprintln!(
                    "recovery reconcile: orphan {} cancel failed (best-effort): {err:?}",
                    file.file_id
                ),
            }
        }
    }
}

fn put_back<E: super::executor::TransferOpExecutor>(
    inner: &Arc<EngineInner<E>>,
    bucket_id: String,
    checks: Vec<(u64, String)>,
) {
    inner
        .recovery_reconcile
        .lock()
        .expect("engine: reconcile lock")
        .pending
        .push(PendingReconcile { bucket_id, checks });
}

fn ledger_matches_shell(kind: &str, payload: &CheckpointPayload) -> bool {
    let shell_kind = match payload.spec {
        PersistedSpec::Upload { .. } => "upload",
        PersistedSpec::UploadLarge { .. } => "upload_large",
        PersistedSpec::Download { .. } => "download",
        PersistedSpec::CopyMove { .. } => "copy_move",
        PersistedSpec::CopyLarge { .. } => "copy_large",
        PersistedSpec::DeleteVersions { .. } => "perm_delete",
        PersistedSpec::TrashMove { .. } => "trash_delete",
    };
    if kind != shell_kind {
        return false;
    }
    // Multipart shell always carries progress; one-shot never does.
    // Same law for perm-delete AND trash-delete: their delete progress
    // always rides the shell.
    matches!(
        (
            payload.large.is_some(),
            payload.delete.is_some(),
            shell_kind
        ),
        (true, _, "upload_large")
            | (true, _, "copy_large")
            | (_, true, "perm_delete")
            | (_, true, "trash_delete")
            | (false, _, "upload")
            | (false, _, "download")
            | (false, _, "copy_move")
    )
}

fn multipart_bytes_done(spec: &JobSpec, large: Option<&LargeJobProgress>) -> u64 {
    let (Some(plan), Some(large)) = (
        match spec {
            JobSpec::UploadLarge { plan, .. } | JobSpec::CopyLarge { plan, .. } => Some(plan),
            _ => None,
        },
        large,
    ) else {
        return 0;
    };
    plan.iter()
        .filter(|slice| large.completed.iter().any(|(n, _)| *n == slice.number))
        .map(|slice| slice.len)
        .sum()
}

fn multipart_bytes_total(payload: &CheckpointPayload) -> u64 {
    match (&payload.spec, &payload.large) {
        (
            PersistedSpec::UploadLarge { plan, .. } | PersistedSpec::CopyLarge { plan, .. },
            Some(_),
        ) => into_parts(plan).iter().map(|p| p.len).sum(),
        // Perm-delete: the frozen plan's byte budget (markers contribute 0).
        (PersistedSpec::DeleteVersions { targets, .. }, _) => targets.iter().map(|t| t.bytes).sum(),
        // Trash delete: the copy leg moves the head bytes; the delete legs
        // remove everything else — the same non-head law as bytes_total
        // (the head version is never counted twice).
        (
            PersistedSpec::TrashMove {
                source_file_id,
                expected_bytes,
                targets,
                ..
            },
            _,
        ) => {
            expected_bytes.unwrap_or(0)
                + targets
                    .iter()
                    .filter(|t| t.file_id != *source_file_id)
                    .map(|t| t.bytes)
                    .sum::<u64>()
        }
        (
            PersistedSpec::Upload { .. }
            | PersistedSpec::Download { .. }
            | PersistedSpec::CopyMove { .. },
            _,
        ) => 0,
        (PersistedSpec::UploadLarge { .. } | PersistedSpec::CopyLarge { .. }, None) => 0,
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
