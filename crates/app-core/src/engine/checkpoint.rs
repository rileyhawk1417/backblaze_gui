//! Durable checkpoint shell (T011 slice 1).
//!
//! Law: the engine stays DB-agnostic — it knows the [`CheckpointSink`] seam
//! (save/clear/load_all) exactly like the T010 slice-4 history sink. The
//! production sink writes the `transfer_jobs` ledger row AND the
//! `transfer_checkpoints.payload_json` shell through `shared_db()`.
//!
//! What is durable: a serde mirror of the job spec as PATHS (`memory`
//! payloads and null-destination downloads are intentionally recognizable as
//! non-resumable) plus the multipart progress (file_id, completed part
//! receipts, finished). `bytes_done` is NOT in the shell: small jobs resume
//! as re-runs (claim-time byte reset), multipart progress is recomputed from
//! the completed part list.
//!
//! What deliberately is NOT durable: in-memory payloads (process death loses
//! the bytes — recovery marks those jobs interrupted), and the queue state
//! of not-yet-claimed jobs (nothing was mutated, nothing to recover).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::core::LargeJobProgress;
use super::job::{DeleteTarget, JobId, JobSpec, PartSlice, PayloadSource};
use crate::db::{JobRecord, shared_db};
use crate::engine::core::DeleteVersionsProgress;

/// Shell schema version — bump on any payload format change (recovery can
/// then retire unreadable shells loudly instead of guessing).
pub const CHECKPOINT_PAYLOAD_VERSION: u32 = 1;

pub type CheckpointSinkError = String;

/// One unfinished ledger row + its durable shell, as recovery reads it.
#[derive(Debug, Clone)]
pub struct LoadedLedger {
    pub record: JobRecord,
    /// `None` = ledger row without a checkpoint payload (corrupt shell —
    /// recovery treats the job as interrupted with a loud reason).
    pub payload_json: Option<String>,
}

/// The persistence seam. `save` writes (or upserts) ledger row + shell;
/// `clear` removes both (settled jobs leave no resume state); `load_all`
/// feeds the recovery scan.
pub trait CheckpointSink: Send + Sync + 'static {
    fn save(&self, record: &JobRecord, payload_json: &str) -> Result<(), CheckpointSinkError>;
    fn clear(&self, job_id: JobId);
    fn load_all(&self) -> Result<Vec<LoadedLedger>, CheckpointSinkError>;
}

/// Hostless default: persistence calls are cheap no-ops.
pub struct NoopCheckpoints;

impl CheckpointSink for NoopCheckpoints {
    fn save(&self, _record: &JobRecord, _payload_json: &str) -> Result<(), CheckpointSinkError> {
        Ok(())
    }
    fn clear(&self, _job_id: JobId) {}
    fn load_all(&self) -> Result<Vec<LoadedLedger>, CheckpointSinkError> {
        Ok(Vec::new())
    }
}

/// Test sink: the in-process "disk". Recovery tests drop the engine and
/// rebuild from this map — the process-death simulation without SQLite.
#[derive(Default)]
pub struct MemoryCheckpoints {
    rows: Mutex<HashMap<u64, (JobRecord, String)>>,
}

impl MemoryCheckpoints {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.rows.lock().expect("memory checkpoint: lock").len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows
            .lock()
            .expect("memory checkpoint: lock")
            .is_empty()
    }

    pub fn payload_of(&self, job_id: JobId) -> Option<String> {
        self.rows
            .lock()
            .expect("memory checkpoint: lock")
            .get(&job_id)
            .map(|(_, payload)| payload.clone())
    }
}

impl CheckpointSink for MemoryCheckpoints {
    fn save(&self, record: &JobRecord, payload_json: &str) -> Result<(), CheckpointSinkError> {
        self.rows
            .lock()
            .expect("memory checkpoint: lock")
            .insert(record.job_id, (record.clone(), payload_json.to_owned()));
        Ok(())
    }
    fn clear(&self, job_id: JobId) {
        self.rows
            .lock()
            .expect("memory checkpoint: lock")
            .remove(&job_id);
    }
    fn load_all(&self) -> Result<Vec<LoadedLedger>, CheckpointSinkError> {
        let rows = self.rows.lock().expect("memory checkpoint: lock");
        let mut out: Vec<LoadedLedger> = rows
            .iter()
            .map(|(_, (record, payload))| LoadedLedger {
                record: record.clone(),
                payload_json: Some(payload.clone()),
            })
            .collect();
        out.sort_by_key(|l| l.record.job_id);
        Ok(out)
    }
}

/// Production sink: one `app.db` via `shared_db()` (same law as `DbHistory`).
pub struct DbCheckpoints;

impl CheckpointSink for DbCheckpoints {
    fn save(&self, record: &JobRecord, payload_json: &str) -> Result<(), CheckpointSinkError> {
        shared_db()
            .with(|db| db.record_job_with_checkpoint(record, payload_json))
            .map_err(|e| format!("app database: {e}"))
    }
    fn clear(&self, job_id: JobId) {
        if let Err(e) = shared_db().with(|db| db.delete_job_and_checkpoint(job_id)) {
            eprintln!("checkpoint clear failed for job {job_id}: {e}");
        }
    }
    fn load_all(&self) -> Result<Vec<LoadedLedger>, CheckpointSinkError> {
        shared_db()
            .with(|db| db.load_unfinished_jobs())
            .map(|rows| {
                rows.into_iter()
                    .map(|(record, payload_json)| LoadedLedger {
                        record,
                        payload_json,
                    })
                    .collect()
            })
            .map_err(|e| format!("app database: {e}"))
    }
}

// ------------------------------------------------------------------ shell

/// The durable multipart progress — mirrors the engine-internal
/// `LargeJobProgress` exactly (field names match so recovery is legible).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedLarge {
    /// Set once `b2_start_large_file` is absorbed (the wire object exists).
    pub file_id: Option<String>,
    /// (part_number, server-acknowledged sha1) in plan order.
    pub completed: Vec<(u32, String)>,
    pub finished: bool,
}

impl PersistedLarge {
    pub fn from_progress(progress: &LargeJobProgress) -> Self {
        Self {
            file_id: progress.file_id.clone(),
            completed: progress.completed.clone(),
            finished: progress.finished,
        }
    }

    pub fn to_progress(&self) -> LargeJobProgress {
        LargeJobProgress {
            file_id: self.file_id.clone(),
            completed: self.completed.clone(),
            finished: self.finished,
        }
    }
}

/// The shell copy of `DeleteVersions` progress: absorbed ids only. The
/// plan itself already rides the spec, so the loader's "first non-
/// absorbed target" is recomputable from spec + shell — no index
/// duplication (T017 slice-3 resume law: shell = which deletes are
/// DONE, spec = which deletes EXIST).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedDelete {
    pub deleted: Vec<String>,
}

impl PersistedDelete {
    pub fn from_progress(progress: &DeleteVersionsProgress) -> Self {
        Self {
            deleted: progress.deleted.clone(),
        }
    }

    pub fn to_progress(&self) -> DeleteVersionsProgress {
        DeleteVersionsProgress {
            deleted: self.deleted.clone(),
        }
    }
}

/// A planned part (mirrors `PartSlice`; serde-friendly shell copy).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedPart {
    pub number: u32,
    pub offset: u64,
    pub len: u64,
}

impl From<&PartSlice> for PersistedPart {
    fn from(slice: &PartSlice) -> Self {
        Self {
            number: slice.number,
            offset: slice.offset,
            len: slice.len,
        }
    }
}

/// Where an upload's bytes live across process death. `Memory` jobs are
/// structurally unresumable (the bytes die with the process) — the shell
/// keeps the marker so recovery can interrupt them with a loud reason
/// instead of silently dropping the ledger row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersistedSource {
    Memory,
    File { path: String },
}

/// The full spec mirror. Tag = spec kind; every wire-relevant field rides
/// along so a recovered job re-stages ops exactly as the original would.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub struct PersistedDeleteTarget {
    pub file_id: String,
    pub file_name: String,
    pub bytes: u64,
}

impl From<&DeleteTarget> for PersistedDeleteTarget {
    fn from(target: &DeleteTarget) -> Self {
        Self {
            file_id: target.file_id.clone(),
            file_name: target.file_name.clone(),
            bytes: target.bytes,
        }
    }
}

/// The full spec mirror. Tag = spec kind; every wire-relevant field rides
/// along so a recovered job re-stages ops exactly as the original would.
/// `PersistedDeleteTarget` mirrors one frozen delete target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PersistedSpec {
    Upload {
        connection_id: u64,
        bucket_id: String,
        file_name: String,
        content_type: String,
        source: PersistedSource,
        expected_sha1: Option<String>,
    },
    UploadLarge {
        connection_id: u64,
        bucket_id: String,
        file_name: String,
        content_type: String,
        source: PersistedSource,
        plan: Vec<PersistedPart>,
        expected_sha1: Option<String>,
    },
    Download {
        connection_id: u64,
        bucket_id: String,
        file_id: String,
        file_name: String,
        expected_sha1: String,
        /// `None` = memory-only receipt — not resumable (the bytes are gone).
        destination: Option<String>,
    },
    CopyMove {
        connection_id: u64,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
        delete_source: bool,
        expected_sha1: Option<String>,
        expected_bytes: Option<u64>,
    },
    /// Recycle-bin delete (T028 slice 3): CopyMove's copy leg + the
    /// WHOLE original stack frozen as delete targets — both halves ride
    /// the shell verbatim; delete progress accrues in the `delete` field.
    TrashMove {
        connection_id: u64,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
        expected_sha1: Option<String>,
        expected_bytes: Option<u64>,
        targets: Vec<PersistedDeleteTarget>,
    },
    /// Sliced server-side copy (> 5 GB single-call ceiling, T016 slice 2).
    /// Same family as UploadLarge: the plan rides the shell, multipart
    /// progress accumulates in `large`, and the resume point is "first
    /// non-absorbed slice" — restart-at-copy does NOT apply (a re-START
    /// would re-copy everything already server-side).
    CopyLarge {
        connection_id: u64,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
        content_type: String,
        delete_source: bool,
        plan: Vec<PersistedPart>,
        expected_bytes: u64,
    },
    /// Frozen plan of the permanent-delete job (T017 slice 3): the full
    /// target list rides with the job; the shell only adds progress.
    DeleteVersions {
        connection_id: u64,
        bucket_id: String,
        key: String,
        targets: Vec<PersistedDeleteTarget>,
    },
}

/// The shell as it is stored in `transfer_checkpoints.payload_json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckpointPayload {
    pub payload_version: u32,
    pub spec: PersistedSpec,
    /// Multipart progress; `None` for one-shot specs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large: Option<PersistedLarge>,
    /// Permanent-delete progress (absorbed ids); `None` for every other
    /// spec. Kept separate from `large` (per-kind progress stays one
    /// field per shape — the serde shell stays trivially inspectable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete: Option<PersistedDelete>,
    /// CopyLarge move-leg flag (`deleted`): whether the source-version
    /// delete after the finish was absorbed. Persisted because the only
    /// window where it matters (finish+persist landed, delete absorbed,
    /// shell persist crashed) would otherwise re-stage a now-gone source —
    /// re-absorbed as a real failure since the not_found tolerance is
    /// DeleteVersions-only by law.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_large: Option<PersistedCopyLarge>,
}

/// The shell copy of CopyLarge's delete-leg flag. The multipart copy
/// progress itself rides `large` (same shape as uploads — parts + finish);
/// only the post-finish delete lives here, matching the T017 separation:
/// per-kind progress stays one field per shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedCopyLarge {
    /// Set once the move's source-version delete was absorbed (post-finish).
    pub deleted: bool,
}

impl CheckpointPayload {
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    pub fn from_json(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(json)
    }
}

// ---------------------------------------------------------------- mappers

fn persisted_source_of(source: &PayloadSource) -> PersistedSource {
    match source {
        PayloadSource::Memory(_) => PersistedSource::Memory,
        PayloadSource::File(path) => PersistedSource::File {
            path: path.to_string_lossy().into_owned(),
        },
    }
}

impl From<&JobSpec> for PersistedSpec {
    fn from(spec: &JobSpec) -> Self {
        match spec {
            JobSpec::Upload {
                connection_id,
                bucket_id,
                file_name,
                content_type,
                source,
                expected_sha1,
            } => Self::Upload {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                file_name: file_name.clone(),
                content_type: content_type.clone(),
                source: persisted_source_of(source),
                expected_sha1: expected_sha1.clone(),
            },
            JobSpec::UploadLarge {
                connection_id,
                bucket_id,
                file_name,
                content_type,
                source,
                plan,
                expected_sha1,
            } => Self::UploadLarge {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                file_name: file_name.clone(),
                content_type: content_type.clone(),
                source: persisted_source_of(source),
                plan: plan.iter().map(PersistedPart::from).collect(),
                expected_sha1: expected_sha1.clone(),
            },
            JobSpec::CopyMove {
                connection_id,
                bucket_id,
                source_file_id,
                source_file_name,
                dest_file_name,
                delete_source,
                expected_sha1,
                expected_bytes,
            } => Self::CopyMove {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                source_file_id: source_file_id.clone(),
                source_file_name: source_file_name.clone(),
                dest_file_name: dest_file_name.clone(),
                delete_source: *delete_source,
                expected_sha1: expected_sha1.clone(),
                expected_bytes: *expected_bytes,
            },
            JobSpec::CopyLarge {
                connection_id,
                bucket_id,
                source_file_id,
                source_file_name,
                dest_file_name,
                content_type,
                delete_source,
                plan,
                expected_bytes,
            } => Self::CopyLarge {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                source_file_id: source_file_id.clone(),
                source_file_name: source_file_name.clone(),
                dest_file_name: dest_file_name.clone(),
                content_type: content_type.clone(),
                delete_source: *delete_source,
                plan: plan.iter().map(PersistedPart::from).collect(),
                expected_bytes: *expected_bytes,
            },
            JobSpec::DeleteVersions {
                connection_id,
                bucket_id,
                key,
                targets,
            } => Self::DeleteVersions {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                key: key.clone(),
                targets: targets.iter().map(PersistedDeleteTarget::from).collect(),
            },
            JobSpec::TrashMove {
                connection_id,
                bucket_id,
                source_file_id,
                source_file_name,
                dest_file_name,
                expected_sha1,
                expected_bytes,
                targets,
            } => Self::TrashMove {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                source_file_id: source_file_id.clone(),
                source_file_name: source_file_name.clone(),
                dest_file_name: dest_file_name.clone(),
                expected_sha1: expected_sha1.clone(),
                expected_bytes: *expected_bytes,
                targets: targets.iter().map(PersistedDeleteTarget::from).collect(),
            },
            JobSpec::Download {
                connection_id,
                bucket_id,
                file_id,
                file_name,
                expected_sha1,
                destination,
            } => Self::Download {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                file_id: file_id.clone(),
                file_name: file_name.clone(),
                expected_sha1: expected_sha1.clone(),
                destination: destination
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            },
        }
    }
}

/// Rehydrate a `JobSpec` from the shell. `Err(reason)` marks jobs recovery
/// cannot resume: memory PAYLOADS only (upload sources — the bytes die with
/// the process). Destination-less downloads and disk-file specs all resume
/// as re-runs: the wire objects and source files survive process death.
pub fn spec_from_persisted(persisted: &PersistedSpec) -> Result<JobSpec, String> {
    fn source_from(persisted: &PersistedSource, what: &str) -> Result<PayloadSource, String> {
        match persisted {
            PersistedSource::Memory => {
                Err(format!("{what}: in-memory payload lost at process death"))
            }
            PersistedSource::File { path } => Ok(PayloadSource::File(PathBuf::from(path))),
        }
    }
    match persisted {
        PersistedSpec::Upload {
            connection_id,
            bucket_id,
            file_name,
            content_type,
            source,
            expected_sha1,
        } => Ok(JobSpec::Upload {
            connection_id: *connection_id,
            bucket_id: bucket_id.clone(),
            file_name: file_name.clone(),
            content_type: content_type.clone(),
            source: source_from(source, "small upload")?,
            expected_sha1: expected_sha1.clone(),
        }),
        PersistedSpec::UploadLarge {
            connection_id,
            bucket_id,
            file_name,
            content_type,
            source,
            plan,
            expected_sha1,
        } => {
            let plan: Vec<PartSlice> = plan
                .iter()
                .map(|p| PartSlice {
                    number: p.number,
                    offset: p.offset,
                    len: p.len,
                })
                .collect();
            Ok(JobSpec::UploadLarge {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                file_name: file_name.clone(),
                content_type: content_type.clone(),
                source: source_from(source, "multipart upload")?,
                plan: plan.into(),
                expected_sha1: expected_sha1.clone(),
            })
        }
        PersistedSpec::CopyMove {
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            delete_source,
            expected_sha1,
            expected_bytes,
        } => Ok(JobSpec::CopyMove {
            connection_id: *connection_id,
            bucket_id: bucket_id.clone(),
            source_file_id: source_file_id.clone(),
            source_file_name: source_file_name.clone(),
            dest_file_name: dest_file_name.clone(),
            delete_source: *delete_source,
            expected_sha1: expected_sha1.clone(),
            expected_bytes: *expected_bytes,
        }),
        PersistedSpec::CopyLarge {
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            content_type,
            delete_source,
            plan,
            expected_bytes,
        } => {
            let plan: Vec<PartSlice> = plan
                .iter()
                .map(|p| PartSlice {
                    number: p.number,
                    offset: p.offset,
                    len: p.len,
                })
                .collect();
            Ok(JobSpec::CopyLarge {
                connection_id: *connection_id,
                bucket_id: bucket_id.clone(),
                source_file_id: source_file_id.clone(),
                source_file_name: source_file_name.clone(),
                dest_file_name: dest_file_name.clone(),
                content_type: content_type.clone(),
                delete_source: *delete_source,
                plan: plan.into(),
                expected_bytes: *expected_bytes,
            })
        }
        PersistedSpec::Download {
            connection_id,
            bucket_id,
            file_id,
            file_name,
            expected_sha1,
            destination,
        } => Ok(JobSpec::Download {
            connection_id: *connection_id,
            bucket_id: bucket_id.clone(),
            file_id: file_id.clone(),
            file_name: file_name.clone(),
            expected_sha1: expected_sha1.clone(),
            destination: destination.as_ref().map(PathBuf::from),
        }),
        PersistedSpec::DeleteVersions {
            connection_id,
            bucket_id,
            key,
            targets,
        } => Ok(JobSpec::DeleteVersions {
            connection_id: *connection_id,
            bucket_id: bucket_id.clone(),
            key: key.clone(),
            targets: targets
                .iter()
                .map(|t| DeleteTarget {
                    file_id: t.file_id.clone(),
                    file_name: t.file_name.clone(),
                    bytes: t.bytes,
                })
                .collect::<Vec<_>>()
                .into(),
        }),
        // Trash jobs have no payload to lose — always resumable as-is.
        PersistedSpec::TrashMove {
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            expected_sha1,
            expected_bytes,
            targets,
        } => Ok(JobSpec::TrashMove {
            connection_id: *connection_id,
            bucket_id: bucket_id.clone(),
            source_file_id: source_file_id.clone(),
            source_file_name: source_file_name.clone(),
            dest_file_name: dest_file_name.clone(),
            expected_sha1: expected_sha1.clone(),
            expected_bytes: *expected_bytes,
            targets: targets
                .iter()
                .map(|t| DeleteTarget {
                    file_id: t.file_id.clone(),
                    file_name: t.file_name.clone(),
                    bytes: t.bytes,
                })
                .collect::<Vec<_>>()
                .into(),
        }),
    }
}

/// Build the durable shell payload for a job's current state.
///
/// `copy_large_delete_done` carries CopyLarge's move-leg flag — `Some(flag)`
/// for CopyLarge jobs only (the multipart copy state rides `large`); every
/// other spec passes `None`. CopyMove's own progress is deliberately NOT
/// persisted (the restart-at-copy law: a recovered copy/move re-copies).
pub fn payload_of(
    spec: &JobSpec,
    large: Option<&LargeJobProgress>,
    delete: Option<&DeleteVersionsProgress>,
    copy_large_delete_done: Option<bool>,
) -> CheckpointPayload {
    CheckpointPayload {
        payload_version: CHECKPOINT_PAYLOAD_VERSION,
        spec: PersistedSpec::from(spec),
        large: large.map(PersistedLarge::from_progress),
        delete: delete.map(PersistedDelete::from_progress),
        copy_large: copy_large_delete_done.map(|deleted| PersistedCopyLarge { deleted }),
    }
}

/// The ledger row for a job's current state (the recovery scan's input).
pub fn ledger_row_of(job_id: JobId, spec: &JobSpec, large: Option<&LargeJobProgress>) -> JobRecord {
    let kind = match spec {
        JobSpec::Upload { .. } => "upload",
        JobSpec::UploadLarge { .. } => "upload_large",
        JobSpec::Download { .. } => "download",
        JobSpec::CopyMove { .. } => "copy_move",
        JobSpec::CopyLarge { .. } => "copy_large",
        JobSpec::DeleteVersions { .. } => "perm_delete",
        JobSpec::TrashMove { .. } => "trash_delete",
    };
    let local_path = match spec {
        JobSpec::Upload { source, .. } | JobSpec::UploadLarge { source, .. } => match source {
            PayloadSource::Memory(_) => String::new(),
            PayloadSource::File(path) => path.to_string_lossy().into_owned(),
        },
        JobSpec::Download { destination, .. } => destination
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        // Copy/move is server-side — no local path exists to mirror.
        JobSpec::CopyMove { dest_file_name, .. } => dest_file_name.clone(),
        JobSpec::CopyLarge { dest_file_name, .. } => dest_file_name.clone(),
        // Trash delete: the destination key is the trash parking spot —
        // the row shows where it went (the ledger's remote_key stays the
        // ORIGINAL; see history.rs for the same split).
        JobSpec::TrashMove { dest_file_name, .. } => dest_file_name.clone(),
        // Permanent delete: the key IS the remote key; no local path.
        JobSpec::DeleteVersions { .. } => String::new(),
    };
    let expected_sha1 = match spec {
        JobSpec::Upload { expected_sha1, .. } | JobSpec::UploadLarge { expected_sha1, .. } => {
            expected_sha1.clone().unwrap_or_else(|| "none".to_owned())
        }
        JobSpec::Download { expected_sha1, .. } => expected_sha1.clone(),
        JobSpec::CopyMove { expected_sha1, .. } => {
            expected_sha1.clone().unwrap_or_else(|| "none".to_owned())
        }
        // Sliced copies carry no verifiable whole-file digest either — the
        // server echoes "none" for assembled files.
        JobSpec::CopyLarge { .. } => "none".to_owned(),
        // Trash delete: the COPY leg is digest-comparable (CopyMove law,
        // "none" for parts-assembled — trash copies are one-call only).
        JobSpec::TrashMove { expected_sha1, .. } => {
            expected_sha1.clone().unwrap_or_else(|| "none".to_owned())
        }
        // Perm-delete has no digest — a content-less operation.
        JobSpec::DeleteVersions { .. } => "none".to_owned(),
    };
    let (parts_sent, parts_total) = match large {
        Some(progress) => (
            progress.completed.len() as u64,
            match spec {
                JobSpec::UploadLarge { plan, .. } | JobSpec::CopyLarge { plan, .. } => {
                    plan.len() as u64
                }
                _ => 0,
            },
        ),
        None => (0, 0),
    };
    JobRecord {
        job_id,
        kind: kind.to_owned(),
        bucket_id: spec_bucket_id(spec).to_owned(),
        remote_key: spec.name().to_owned(),
        local_path,
        expected_sha1,
        acked_sha1: None,
        parts_sent,
        parts_total,
        total_bytes: spec.bytes_total(),
    }
}

fn spec_bucket_id(spec: &JobSpec) -> &str {
    match spec {
        JobSpec::Upload { bucket_id, .. }
        | JobSpec::UploadLarge { bucket_id, .. }
        | JobSpec::Download { bucket_id, .. }
        | JobSpec::DeleteVersions { bucket_id, .. }
        | JobSpec::CopyMove { bucket_id, .. }
        | JobSpec::CopyLarge { bucket_id, .. }
        | JobSpec::TrashMove { bucket_id, .. } => bucket_id,
    }
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    fn small_file_spec(source: &str) -> JobSpec {
        JobSpec::Upload {
            connection_id: 7,
            bucket_id: "bucket".into(),
            file_name: "resume.bin".into(),
            content_type: "application/octet-stream".into(),
            source: PayloadSource::File(source.into()),
            expected_sha1: Some("abc".into()),
        }
    }

    fn multipart_spec(path: &str) -> JobSpec {
        JobSpec::UploadLarge {
            connection_id: 7,
            bucket_id: "bucket".into(),
            file_name: "large.bin".into(),
            content_type: "application/octet-stream".into(),
            source: PayloadSource::File(path.into()),
            plan: vec![
                PartSlice {
                    number: 1,
                    offset: 0,
                    len: 100,
                },
                PartSlice {
                    number: 2,
                    offset: 100,
                    len: 60,
                },
            ]
            .into(),
            expected_sha1: Some("def".into()),
        }
    }

    #[test]
    fn payload_round_trips_specs_and_multipart_progress() {
        let large = LargeJobProgress {
            file_id: Some("4_zpart1".into()),
            completed: vec![(1, "digest1".into())],
            ..Default::default()
        };
        let payload = payload_of(&multipart_spec("/tmp/large.bin"), Some(&large), None, None);

        let json = payload.to_json().expect("payload serializes");
        let back = CheckpointPayload::from_json(&json).expect("payload parses");
        assert_eq!(back.payload_version, CHECKPOINT_PAYLOAD_VERSION);
        assert_eq!(back, payload, "round trip is exact");

        // The wire-level spec survives: file_id + part 1 digest.
        let progress = back
            .large
            .as_ref()
            .expect("multipart shell present")
            .to_progress();
        assert_eq!(progress.file_id.as_deref(), Some("4_zpart1"));
        assert_eq!(progress.completed, vec![(1u32, "digest1".to_owned())]);
        assert!(!progress.finished);
    }

    #[test]
    fn ledger_row_maps_every_column_for_all_kinds() {
        let small = ledger_row_of(5, &small_file_spec("/tmp/resume.bin"), None);
        assert!(
            small.job_id == 5
                && small.kind == "upload"
                && small.bucket_id == "bucket"
                && small.remote_key == "resume.bin"
                && small.local_path == "/tmp/resume.bin"
                && small.expected_sha1 == "abc",
            "small spec maps every ledger column"
        );
        assert_eq!((small.parts_sent, small.parts_total), (0, 0));

        let large_progress = LargeJobProgress::default();
        let mut large_progress = large_progress;
        large_progress.completed = vec![(1, "d".into())];
        let large = ledger_row_of(6, &multipart_spec("/tmp/large.bin"), Some(&large_progress));
        assert_eq!(large.kind, "upload_large");
        assert_eq!(
            (large.parts_sent, large.parts_total),
            (1, 2),
            "absorbed part reflected"
        );
        assert_eq!(large.total_bytes, 160);

        let download = JobSpec::Download {
            connection_id: 7,
            bucket_id: "bucket".into(),
            file_id: "4_f_gone".into(),
            file_name: "dl.bin".into(),
            expected_sha1: "aaa".into(),
            destination: Some("/tmp/dl.bin".into()),
        };
        let row = ledger_row_of(8, &download, None);
        assert_eq!(row.kind, "download");
        assert_eq!(row.remote_key, "dl.bin");
        assert_eq!(row.local_path, "/tmp/dl.bin");
    }

    #[test]
    fn memory_payloads_are_recognizable_and_unresumable() {
        let memory_spec = JobSpec::Upload {
            connection_id: 7,
            bucket_id: "bucket".into(),
            file_name: "buffer.bin".into(),
            content_type: "application/octet-stream".into(),
            source: PayloadSource::Memory(std::sync::Arc::new(vec![1, 2, 3])),
            expected_sha1: None,
        };
        let payload = payload_of(&memory_spec, None, None, None);
        let json = payload.to_json().expect("memory spec serializes");
        let back = CheckpointPayload::from_json(&json).expect("memory spec parses");
        assert!(
            matches!(
                back.spec,
                PersistedSpec::Upload {
                    source: PersistedSource::Memory,
                    ..
                }
            ),
            "the memory marker rides the shell"
        );
        let reason = spec_from_persisted(&back.spec).expect_err("memory payload unresumable");
        assert!(
            reason.contains("in-memory payload lost"),
            "reason: {reason}"
        );

        // Memory-only downloads are RESUMABLE as re-runs: the bytes live
        // on B2 (idempotent fetch), unlike memory-source uploads whose
        // payload dies with the process — destination round-trips exactly.
        let download = JobSpec::Download {
            connection_id: 7,
            bucket_id: "bucket".into(),
            file_id: "4_f_x".into(),
            file_name: "mem.bin".into(),
            expected_sha1: "sha".into(),
            destination: None,
        };
        let payload = payload_of(&download, None, None, None);
        let json = payload.to_json().expect("download spec serializes");
        let back = CheckpointPayload::from_json(&json).expect("download spec parses");
        assert!(
            matches!(
                back.spec,
                PersistedSpec::Download {
                    destination: None,
                    ..
                }
            ),
            "the destination-less marker survives the round trip"
        );
        let resumed = spec_from_persisted(&back.spec)
            .expect("memory-only downloads resume as re-runs — bytes live on B2");
        assert!(matches!(
            resumed,
            JobSpec::Download {
                destination: None,
                ..
            }
        ));
    }

    #[test]
    fn memory_sink_saves_clears_and_loads_sorted() {
        let sink = MemoryCheckpoints::new();
        let spec = small_file_spec("/tmp/a.bin");
        let row = ledger_row_of(2, &spec, None);
        let payload = payload_of(&spec, None, None, None).to_json().unwrap();
        sink.save(&row, &payload).unwrap();
        let spec_b = small_file_spec("/tmp/b.bin");
        let row_b = ledger_row_of(1, &spec_b, None);
        sink.save(
            &row_b,
            &payload_of(&spec_b, None, None, None).to_json().unwrap(),
        )
        .unwrap();

        let loaded = sink.load_all().unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].record.job_id, 1, "sorted by job id");
        assert_eq!(loaded[1].record.job_id, 2);
        assert!(loaded[1].payload_json.is_some());

        sink.clear(2);
        assert_eq!(sink.len(), 1);
        assert!(sink.payload_of(2).is_none());
        assert_eq!(
            sink.load_all().unwrap().len(),
            1,
            "cleared rows vanish from recovery"
        );
    }

    #[test]
    fn unknown_payload_version_is_still_parseable_structurally() {
        // Recovery (slice 1) fails the shell loud on version mismatch; the
        // parse itself stays independent of the version — the FIELD carries it.
        let json = r#"{"payload_version":999,"spec":{"kind":"upload","connection_id":1,
        "bucket_id":"b","file_name":"f","content_type":"c","source":{"file":{"path":"/p"}},
        "expected_sha1":null}}"#;
        let payload =
            CheckpointPayload::from_json(json).expect("unknown version parses structurally");
        assert_eq!(payload.payload_version, 999);
    }
    // --- T016 slice 2: CopyLarge shells round-trip with BOTH the multipart
    // ledger (file id, part echoes, finish flag) AND the move-leg flag.

    fn copy_large_spec(delete_source: bool) -> JobSpec {
        JobSpec::CopyLarge {
            connection_id: 7,
            bucket_id: "bucket".into(),
            source_file_id: "4_srcxl".into(),
            source_file_name: "src/huge.bin".into(),
            dest_file_name: "dst/huge.bin".into(),
            content_type: "application/pdf".into(),
            delete_source,
            plan: vec![
                PartSlice {
                    number: 1,
                    offset: 0,
                    len: 100,
                },
                PartSlice {
                    number: 2,
                    offset: 100,
                    len: 60,
                },
            ]
            .into(),
            expected_bytes: 160,
        }
    }

    #[test]
    fn payload_round_trips_sliced_copy_progress_and_move_leg() {
        let large = LargeJobProgress {
            file_id: Some("4_zcpdst".into()),
            completed: vec![(1, "echo1".into()), (2, "echo2".into())],
            finished: true,
        };
        let payload = payload_of(&copy_large_spec(true), Some(&large), None, Some(true));

        let json = payload.to_json().expect("payload serializes");
        let back = CheckpointPayload::from_json(&json).expect("payload parses");
        assert_eq!(back, payload, "round trip is exact");

        // The multipart ledger survives (the resume-at-next-part input).
        let progress = back
            .large
            .as_ref()
            .expect("sliced-copy shell present")
            .to_progress();
        assert_eq!(progress.file_id.as_deref(), Some("4_zcpdst"));
        assert_eq!(
            progress.completed,
            vec![(1u32, "echo1".to_owned()), (2u32, "echo2".to_owned())]
        );
        assert!(progress.finished);

        // The move-leg flag rides its OWN field (not the CopyMove container).
        assert_eq!(
            back.copy_large.as_ref().map(|c| c.deleted),
            Some(true),
            "the deleted flag round-trips for a finished move"
        );

        // The spec maps back EXACTLY: kinds, plan slices, move flag.
        let spec = spec_from_persisted(&back.spec).expect("CopyLarge spec re-maps");
        match spec {
            JobSpec::CopyLarge {
                source_file_id,
                dest_file_name,
                delete_source,
                expected_bytes,
                plan,
                ..
            } => {
                assert_eq!(source_file_id, "4_srcxl");
                assert_eq!(dest_file_name, "dst/huge.bin");
                assert!(delete_source);
                assert_eq!(expected_bytes, 160);
                assert_eq!(plan.len(), 2);
                assert_eq!((plan[1].offset, plan[1].len), (100, 60));
            }
            other => panic!("expected CopyLarge back out, got {other:?}"),
        }
    }

    #[test]
    fn ledger_row_maps_the_sliced_copy_kind() {
        let progress = LargeJobProgress {
            completed: vec![(1, "e".into())],
            ..Default::default()
        };
        let row = ledger_row_of(9, &copy_large_spec(true), Some(&progress));
        assert_eq!(row.kind, "copy_large");
        assert_eq!(
            row.remote_key, "src/huge.bin",
            "the ledger is WORKING state: it names the SOURCE (interrupt rows lean on this); settled history rows name the destination"
        );
        assert_eq!(row.local_path, "dst/huge.bin");
        assert_eq!(
            (row.parts_sent, row.parts_total),
            (1, 2),
            "plan total drives parts_total"
        );
        assert_eq!(row.total_bytes, 160);
        assert_eq!(
            row.expected_sha1, "none",
            "no whole-file digest exists for copies"
        );
    }
}
