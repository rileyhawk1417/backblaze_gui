//! T012 slice 2 — the engine surface over the boundary.
//!
//! The engine lives in app-core (D2: hostable with no UI alive); Dart is a
//! CLIENT here: it attaches connections, enqueues transfers, watches the
//! event stream, and re-fetches snapshots for truth-on-attach. Everything
//! crossing the boundary is a bridge-owned DTO (law 1); `u64` stays `u64`
//! → Dart `BigInt` (law 2); stream shape is the T002-proven sink-param form.
//!
//! Job ids and engine connection ids are `u64` → `BigInt` on the Dart side —
//! the numbers law applies to identifiers just as much as sizes.

use app_core::engine::{
    BatchKind, BatchSnapshot, BatchState, JobKind, JobOutcome, JobSnapshot, JobState, SkippedChild,
    TransferEvent,
};
use app_core::engine_surface::{EngineFacadeError, TransferEngine, engine as engine_singleton};
use std::sync::Arc;

use crate::frb_generated::StreamSink;

use super::app_surface::{BridgeError, ConnectionHandle, get_app_capabilities};

/// The process' ONE engine handle. Dart calls this once and holds the
/// opaque object; every method forwards into the shared engine.
#[flutter_rust_bridge::frb(opaque)]
pub struct TransferEngineHandle {
    inner: Arc<TransferEngine>,
}

pub fn get_transfer_engine() -> TransferEngineHandle {
    TransferEngineHandle {
        inner: Arc::clone(engine_singleton()),
    }
}

#[derive(Clone, Debug)]
pub struct DirectoryDownloadPreviewChildDto {
    pub original_key: String,
    pub rel_path: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_sha1: String,
}

impl From<app_core::engine_surface::DirectoryDownloadPreviewChild>
    for DirectoryDownloadPreviewChildDto
{
    fn from(c: app_core::engine_surface::DirectoryDownloadPreviewChild) -> Self {
        Self {
            original_key: c.original_key,
            rel_path: c.rel_path,
            file_id: c.file_id,
            content_length: c.content_length,
            content_sha1: c.content_sha1,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct DirectoryDownloadPreviewDto {
    pub children: Vec<DirectoryDownloadPreviewChildDto>,
}

impl From<app_core::engine_surface::DirectoryDownloadPreview> for DirectoryDownloadPreviewDto {
    fn from(p: app_core::engine_surface::DirectoryDownloadPreview) -> Self {
        Self {
            children: p
                .children
                .into_iter()
                .map(DirectoryDownloadPreviewChildDto::from)
                .collect(),
        }
    }
}

/// T029 s3 — one child's fate in a planned directory download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectoryChildActionDto {
    Download,
    Skip,
    SaveAsNew,
    Overwrite,
}

impl From<app_core::engine_surface::DirectoryChildAction> for DirectoryChildActionDto {
    fn from(a: app_core::engine_surface::DirectoryChildAction) -> Self {
        match a {
            app_core::engine_surface::DirectoryChildAction::Download => Self::Download,
            app_core::engine_surface::DirectoryChildAction::Skip => Self::Skip,
            app_core::engine_surface::DirectoryChildAction::SaveAsNew => Self::SaveAsNew,
            app_core::engine_surface::DirectoryChildAction::Overwrite => Self::Overwrite,
        }
    }
}

impl From<DirectoryChildActionDto> for app_core::engine_surface::DirectoryChildAction {
    fn from(a: DirectoryChildActionDto) -> Self {
        match a {
            DirectoryChildActionDto::Download => Self::Download,
            DirectoryChildActionDto::Skip => Self::Skip,
            DirectoryChildActionDto::SaveAsNew => Self::SaveAsNew,
            DirectoryChildActionDto::Overwrite => Self::Overwrite,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DirectoryChildDecisionDto {
    pub key: String,
    pub action: DirectoryChildActionDto,
}

/// T029 s3 — a planned directory download's outcome. `batch_id: None`
/// means every child was skipped: no batch, no rows.
#[derive(Clone, Debug)]
pub struct EnqueuedDirectoryDownloadDto {
    pub batch_id: Option<u64>,
    pub queued: u64,
    pub skipped: u64,
}

impl From<app_core::engine_surface::DirectoryDownloadOutcome> for EnqueuedDirectoryDownloadDto {
    fn from(o: app_core::engine_surface::DirectoryDownloadOutcome) -> Self {
        Self {
            batch_id: o.batch_id,
            queued: o.queued,
            skipped: o.skipped,
        }
    }
}

impl TransferEngineHandle {
    /// Snapshot-on-attach for callers that want just the list (the stream
    /// variant below carries it too, as the first return value).
    pub fn snapshots(&self) -> Result<Vec<JobSnapshotDto>, BridgeError> {
        Ok(self
            .inner
            .snapshots()
            .into_iter()
            .map(JobSnapshotDto::from)
            .collect())
    }

    pub fn snapshot(&self, job_id: u64) -> Result<JobSnapshotDto, BridgeError> {
        self.inner
            .snapshot(job_id)
            .map(JobSnapshotDto::from)
            .ok_or(BridgeError::Local {
                message: format!("no job with id {job_id}"),
            })
    }

    /// Enqueue a file upload. Planning happens app-core-side (D1: the
    /// bridge never imports b2-client): files above the account's
    /// recommended part size get a multipart slice plan automatically.
    pub fn enqueue_upload_file(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        file_name: String,
        content_type: String,
        source_path: String,
        expected_sha1: Option<String>,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_upload_file(
            engine_connection_id,
            bucket_id,
            file_name,
            content_type,
            source_path,
            expected_sha1,
        )?)
    }

    /// Enqueue a download. `expected_sha1` comes from the listing (the
    /// `contentSha1` carried on every file summary); `destination: None`
    /// keeps the bytes in the receipt (memory), `Some(path)` persists after
    /// integrity. `bucket_id` rides metadata into the history row.
    pub fn enqueue_download(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        file_id: String,
        file_name: String,
        expected_sha1: String,
        destination: Option<String>,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_download(
            engine_connection_id,
            bucket_id,
            file_id,
            file_name,
            expected_sha1,
            destination.map(std::path::PathBuf::from),
        )?)
    }

    /// Server-side copy (T016): source version KEPT. Ids come from the
    /// freshness-scoped browse cache; overwrite into an existing name
    /// accumulates a new version — the confirm layer owns the copy language.
    pub fn enqueue_copy_file(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_copy_file(
            engine_connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
        )?)
    }

    /// Server-side rename (T016): copy + KEEP the source version — the old
    /// name keeps its history (never deletes).
    pub fn enqueue_rename_file(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_rename_file(
            engine_connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
        )?)
    }

    /// Server-side move of ONE file (T016): copy + delete the source
    /// version, sequenced inside one engine job.
    pub fn enqueue_move_file(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_move_file(
            engine_connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
        )?)
    }

    /// Server-side folder move (T016): one copy+delete child per cached row
    /// under the prefix; failures are structural and retry_batch_failed
    /// requeues only the failed children (T015 law). `renames` carries
    /// per-child leaf overrides (rel path under `key_prefix` → new leaf)
    /// minted by the dialog's collision auto-rename (T016 4b).
    pub fn enqueue_move_directory(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key_prefix: String,
        new_prefix: String,
        renames: std::collections::HashMap<String, String>,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_move_directory(
            engine_connection_id,
            bucket_id,
            &key_prefix,
            &new_prefix,
            &renames,
        )?)
    }

    /// Server-side folder copy (T016 4b): the move's fan-out with
    /// delete_source never set — the source folder is left untouched and
    /// destination names accumulate. One CopyMove child per cached row;
    /// oversized children slice server-side (no delete leg to ride).
    pub fn enqueue_copy_directory(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key_prefix: String,
        new_prefix: String,
        renames: std::collections::HashMap<String, String>,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_copy_directory(
            engine_connection_id,
            bucket_id,
            &key_prefix,
            &new_prefix,
            &renames,
        )?)
    }

    /// Per-child truth for 4c's verbose batch rows (T016): snapshots for
    /// every child, enqueue order, riding the engine's own ledger.
    pub fn batch_child_snapshots(&self, batch_id: u64) -> Option<Vec<JobSnapshotDto>> {
        self.inner
            .batch_child_snapshots(batch_id)
            .map(|children| children.into_iter().map(JobSnapshotDto::from).collect())
    }

    /// Restore ONE version of `key` onto the key's own name (T017 slice 2):
    /// a pure-copy engine job — nothing is ever deleted (version-
    /// accumulation law; the "drop newer" idea was rejected as data loss).
    /// The walk + pin + refusals (markers, >5 GB) happen app-core-side from
    /// the LIVE stack. Capability-gated like the history panel.
    pub fn enqueue_restore_version(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key: String,
        version_file_id: String,
    ) -> Result<u64, BridgeError> {
        if !get_app_capabilities().version_management {
            return Err(BridgeError::Local {
                message: "version history is disabled in this build \
                          (version_management capability is off)"
                    .to_owned(),
            });
        }
        Ok(self.inner.enqueue_restore_version(
            engine_connection_id,
            bucket_id,
            key,
            version_file_id,
        )?)
    }

    /// Restore-a-deleted-file (T017 slice 2): delete the name's hide-
    /// marker version (b2's own unhide semantics). Instant, non-
    /// destructive; refuses loud unless the newest row IS the marker.
    pub fn unhide_file(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key: String,
    ) -> Result<(), BridgeError> {
        if !get_app_capabilities().version_management {
            return Err(BridgeError::Local {
                message: "version history is disabled in this build \
                          (version_management capability is off)"
                    .to_owned(),
            });
        }
        self.inner
            .unhide_file(engine_connection_id, bucket_id, key)?;
        Ok(())
    }

    /// Permanent delete of ONE key (T017 slice 3): one engine job over the
    /// frozen COMPLETE versions walk — truncated or empty walks refuse
    /// loud app-core-side; hide markers ride along so the name dies fully.
    /// The confirm dialog (UI slice) owns the destructive language.
    pub fn enqueue_delete_key_permanently(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key: String,
    ) -> Result<u64, BridgeError> {
        if !get_app_capabilities().version_management {
            return Err(BridgeError::Local {
                message: "version history is disabled in this build \
                          (version_management capability is off)"
                    .to_owned(),
            });
        }
        Ok(self
            .inner
            .enqueue_delete_key_permanently(engine_connection_id, bucket_id, key)?)
    }

    /// Recycle-bin delete (T028 slice 3): park the head under `trash/<key>`,
    /// then delete the original's whole frozen stack — ONE composite job
    /// (TrashMove). Same capability gate as the perm-delete verb: the
    /// recycle bin IS version management (the parked copy survives only a
    /// few days and the original's history goes at entry — the delete
    /// confirm must say so).
    pub fn enqueue_delete_to_trash(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key: String,
    ) -> Result<u64, BridgeError> {
        if !get_app_capabilities().version_management {
            return Err(BridgeError::Local {
                message: "recycle bin is disabled in this build \
                          (version_management capability is off)"
                    .to_owned(),
            });
        }
        Ok(self
            .inner
            .enqueue_delete_to_trash(engine_connection_id, bucket_id, key)?)
    }

    /// Recycle-bin restore: a PURE server-side copy of the pinned trash
    /// version back under its original name (the trash copy stays for its
    /// timer — restoring never deletes). Copy-family verb, no extra gate:
    /// it adds a version and destroys nothing.
    pub fn enqueue_restore_from_trash(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        trash_key: String,
        trash_file_id: String,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_restore_from_trash(
            engine_connection_id,
            bucket_id,
            trash_key,
            trash_file_id,
        )?)
    }

    /// Recycle-bin empty: one perm-delete job PER trashed key. The listing
    /// walk refuses truncated loud (a half-seen trash never silently
    /// empties); same capability gate as the delete verb.
    pub fn enqueue_empty_trash(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
    ) -> Result<Vec<u64>, BridgeError> {
        if !get_app_capabilities().version_management {
            return Err(BridgeError::Local {
                message: "recycle bin is disabled in this build \
                          (version_management capability is off)"
                    .to_owned(),
            });
        }
        Ok(self
            .inner
            .enqueue_empty_trash(engine_connection_id, bucket_id)?)
    }

    pub fn pause_job(&self, job_id: u64) -> Result<bool, BridgeError> {
        Ok(self.inner.pause(job_id))
    }

    pub fn resume_job(&self, job_id: u64) -> Result<bool, BridgeError> {
        Ok(self.inner.resume(job_id))
    }

    pub fn cancel_job(&self, job_id: u64) -> Result<bool, BridgeError> {
        Ok(self.inner.cancel(job_id))
    }

    /// Re-queue a failed job (explicit operator action).
    pub fn requeue_job(&self, job_id: u64) -> Result<bool, BridgeError> {
        Ok(self.inner.requeue(job_id))
    }

    /// Drop an engine connection registration (operator action — in-flight
    /// jobs on it fail loud; see app-core docs).
    pub fn detach_connection(&self, engine_connection_id: u64) -> Result<(), BridgeError> {
        let _ = self.inner.detach_session(engine_connection_id);
        Ok(())
    }

    // --- directory fan-out (T015) -----------------------------------------

    /// Enqueue a directory upload (files only; symlinks skipped; empty dir
    /// and permission errors fail loud BEFORE any job exists). Children are
    /// normal engine jobs; returns the batch id for [`Self::batch_snapshot`]
    /// and the batch controls. `key_prefix = ""` targets the bucket root.
    pub fn enqueue_upload_directory(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        source_dir: String,
        key_prefix: String,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_upload_directory(
            engine_connection_id,
            bucket_id,
            &source_dir,
            &key_prefix,
        )?)
    }

    /// Enqueue a directory download from the CACHED view under `key_prefix`
    /// (what the browse view showed is what downloads). Destination paths
    /// mirror the relative keys with the T006 display-name mapping applied
    /// per component; collision suffixes keep distinct keys on distinct
    /// files.
    pub fn enqueue_download_directory(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key_prefix: String,
        destination_dir: String,
    ) -> Result<u64, BridgeError> {
        Ok(self.inner.enqueue_download_directory(
            engine_connection_id,
            bucket_id,
            &key_prefix,
            &destination_dir,
        )?)
    }

    /// T029 s3 — the dialog's planning surface: the cached subtree under
    /// [key_prefix] mapped to mirrored rel paths with the walk's own
    /// numbering. Nothing hashes, nothing writes, no destination needed.
    pub fn preview_download_directory(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key_prefix: String,
    ) -> Result<DirectoryDownloadPreviewDto, BridgeError> {
        Ok(DirectoryDownloadPreviewDto::from(
            self.inner
                .preview_download_directory(engine_connection_id, bucket_id, &key_prefix)?,
        ))
    }

    /// T029 s3 — the PLANNED directory download: the dialog decided every
    /// child (the enqueue-time gate). Skipped children enqueue nothing and
    /// register no rows; every walked key must carry a decision.
    pub fn enqueue_download_directory_planned(
        &self,
        engine_connection_id: u64,
        bucket_id: String,
        key_prefix: String,
        destination_dir: String,
        decisions: Vec<DirectoryChildDecisionDto>,
    ) -> Result<EnqueuedDirectoryDownloadDto, BridgeError> {
        let map = decisions
            .into_iter()
            .map(|d| (d.key, d.action.into()))
            .collect::<std::collections::HashMap<String, app_core::engine_surface::DirectoryChildAction>>();
        Ok(self
            .inner
            .enqueue_download_directory_planned(
                engine_connection_id,
                bucket_id,
                &key_prefix,
                &destination_dir,
                &map,
            )?
            .into())
    }

    pub fn batch_snapshot(&self, batch_id: u64) -> Result<BatchSnapshotDto, BridgeError> {
        self.inner
            .batch_snapshot(batch_id)
            .map(BatchSnapshotDto::from)
            .ok_or(BridgeError::Local {
                message: format!("no batch with id {batch_id}"),
            })
    }

    pub fn batch_snapshots(&self) -> Result<Vec<BatchSnapshotDto>, BridgeError> {
        Ok(self
            .inner
            .batch_snapshots()
            .into_iter()
            .map(BatchSnapshotDto::from)
            .collect())
    }

    pub fn pause_batch(&self, batch_id: u64) -> Result<u64, BridgeError> {
        Ok(self.inner.pause_batch(batch_id) as u64)
    }

    pub fn resume_batch(&self, batch_id: u64) -> Result<u64, BridgeError> {
        Ok(self.inner.resume_batch(batch_id) as u64)
    }

    pub fn cancel_batch(&self, batch_id: u64) -> Result<u64, BridgeError> {
        Ok(self.inner.cancel_batch(batch_id) as u64)
    }

    /// Requeue ONLY the failed children (the batch-retry law: nothing
    /// completed is ever re-sent). Returns how many were requeued.
    pub fn retry_batch_failed(&self, batch_id: u64) -> Result<u64, BridgeError> {
        Ok(self.inner.retry_batch_failed(batch_id) as u64)
    }

    /// Drop an engine connection registration (operator action — in-flight
    pub fn watch_engine_events(
        &self,
        sink: StreamSink<TransferEventDto>,
    ) -> Result<(), BridgeError> {
        // The runtime that runs the engine also runs the forwarding loop —
        // app-core owns it; this call just hands over the subscriber.
        app_core::engine_surface::watch_events(
            &self.inner,
            Box::new(move |event| sink.add(TransferEventDto::from(event.clone())).is_ok()),
        );
        Ok(())
    }
}

/// Human sentence for an error code (T015 family-UX law): the single
/// mapping table lives in app-core (`error_sentences`) so it can be
/// reviewed and localized in one file; the bridge only ferries it. The Dart
/// shell passes the B2 `code` from a `BridgeError_B2`, or the variant key
/// (`transport` / `invalid_response` / `local`) for the others.
pub fn error_sentence(code: String) -> String {
    app_core::error_sentences::sentence_for(&code)
}

/// One settled transfer row (T015 completion: the History view). Bridge
/// mirror of app-core's `HistoryRecord` — no internal types cross (law 1);
/// `job_id`/`total_bytes` ride `u64` → Dart `BigInt` (law 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferHistoryRowDto {
    pub job_id: u64,
    /// `"upload"` or `"download"`.
    pub kind: String,
    pub bucket_id: String,
    pub remote_key: String,
    /// Source (uploads) or destination (downloads) local path; `""` when
    /// the payload rode memory only.
    pub local_path: String,
    /// Planned total — the ledger's `bytes_done` differs on partial work.
    pub total_bytes: u64,
    /// `"completed"`, `"cancelled"` or `"failed"`.
    pub outcome: String,
    /// Failure text for `"failed"` rows, already the human sentence.
    pub error: Option<String>,
}

/// Settled transfer history, newest first (T015 completion slice). Reads
/// the app database directly — history is durable, it never needs a live
/// connection, and it must not touch the engine's live jobs map.
pub fn list_transfer_history(limit: u32) -> Vec<TransferHistoryRowDto> {
    let rows = app_core::db::shared_db()
        .with_sql(|db| db.list_history(limit))
        .unwrap_or_else(|e| {
            // Best-effort by law (matches DbHistory best-effort writes): a
            // broken db yields an empty history, never a wedged UI.
            eprintln!("list_transfer_history read failed: {e}");
            Vec::new()
        });
    rows.into_iter()
        .map(|r| TransferHistoryRowDto {
            job_id: r.job_id,
            kind: r.kind,
            bucket_id: r.bucket_id,
            remote_key: r.remote_key,
            local_path: r.local_path,
            total_bytes: r.total_bytes,
            outcome: r.outcome,
            error: r.error,
        })
        .collect()
}

impl ConnectionHandle {
    /// Ride one live session for both worlds: the shell's synchronous data
    /// calls AND engine transfers (re-auth lands once, for both). Returns
    /// the engine connection id for enqueue calls (u64 → Dart BigInt).
    pub fn attach_to_engine(&self, engine: &TransferEngineHandle) -> Result<u64, BridgeError> {
        Ok(engine.inner.attach_session(self.inner.session()))
    }
}

// --- DTO layer (law 1: mirrors, never re-exports) ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchKindDto {
    DirectoryUpload,
    DirectoryDownload,
    /// Server-side folder move: one copy+delete child per cached row.
    DirectoryMove,
    /// Server-side folder copy: the same fan-out, no delete leg.
    DirectoryCopy,
}

impl From<BatchKind> for BatchKindDto {
    fn from(kind: BatchKind) -> Self {
        match kind {
            BatchKind::DirectoryUpload => BatchKindDto::DirectoryUpload,
            BatchKind::DirectoryDownload => BatchKindDto::DirectoryDownload,
            BatchKind::DirectoryMove => BatchKindDto::DirectoryMove,
            BatchKind::DirectoryCopy => BatchKindDto::DirectoryCopy,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchStateDto {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
}

impl From<BatchState> for BatchStateDto {
    fn from(state: BatchState) -> Self {
        match state {
            BatchState::Queued => BatchStateDto::Queued,
            BatchState::Running => BatchStateDto::Running,
            BatchState::Paused => BatchStateDto::Paused,
            BatchState::Done => BatchStateDto::Done,
            BatchState::Failed => BatchStateDto::Failed,
        }
    }
}

/// Aggregated batch truth (derived from the children on every read — never
/// stored, so it cannot drift). Counts cross as u64 per the numbers law.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSnapshotDto {
    pub batch_id: u64,
    pub kind: BatchKindDto,
    pub name: String,
    pub state: BatchStateDto,
    pub children_total: u64,
    pub children_done: u64,
    pub children_failed: u64,
    pub bytes_total: u64,
    pub bytes_done: u64,
    /// T029 s4 — planned-download children the user skipped (rel path +
    /// size). Empty for every other batch kind. They exist as NO job row;
    /// this list names exactly what was skipped.
    pub skipped: Vec<BatchSkippedChildDto>,
}

/// One skipped child of a planned directory download (T029 s4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSkippedChildDto {
    /// Path relative to the destination — the same rel path the dialog
    /// showed and the engine would have written.
    pub rel_path: String,
    /// Would-have-landed size (u64 per the numbers law).
    pub content_length: u64,
}

impl From<SkippedChild> for BatchSkippedChildDto {
    fn from(s: SkippedChild) -> Self {
        Self {
            rel_path: s.rel_path,
            content_length: s.content_length,
        }
    }
}

impl From<BatchSnapshot> for BatchSnapshotDto {
    fn from(s: BatchSnapshot) -> Self {
        Self {
            batch_id: s.id,
            kind: s.kind.into(),
            name: s.name,
            state: s.state.into(),
            children_total: s.children_total as u64,
            children_done: s.children_done as u64,
            children_failed: s.children_failed as u64,
            bytes_total: s.bytes_total,
            bytes_done: s.bytes_done,
            skipped: s
                .skipped
                .into_iter()
                .map(BatchSkippedChildDto::from)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKindDto {
    Upload,
    Download,
    /// Server-side copy: the source version stays; the destination gains a
    /// new version (version-accumulation law — overwrite into an existing
    /// name accumulates, never replaces silently).
    Copy,
    /// Copy + delete of the SOURCE version, sequenced inside one job (the
    /// delete stages only after the copy receipt; recovery restarts at the
    /// copy — data-loss toward MORE copies, never fewer).
    Move,
    /// Permanent delete of ONE key's whole version stack — one wire delete
    /// per frozen plan target (versions + hide markers), resumed from the
    /// absorb shell after a crash. Irreversible once each target lands.
    PermDelete,
    /// Recycle-bin delete (T028): park the head content under `trash/<key>`
    /// FIRST (the copy leg), then delete the original's stack inside the
    /// same job — the trash copy gates every delete, so a crash leaves a
    /// RESTORABLE parked file rather than lost data.
    TrashDelete,
}

impl From<JobKind> for JobKindDto {
    fn from(kind: JobKind) -> Self {
        match kind {
            JobKind::Upload => JobKindDto::Upload,
            JobKind::Download => JobKindDto::Download,
            JobKind::Copy => JobKindDto::Copy,
            JobKind::Move => JobKindDto::Move,
            JobKind::PermDelete => JobKindDto::PermDelete,
            JobKind::TrashMove => JobKindDto::TrashDelete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobStateDto {
    Queued,
    Running,
    Pausing,
    Paused,
    Cancelling,
    Done,
    Failed,
}

impl From<JobState> for JobStateDto {
    fn from(state: JobState) -> Self {
        match state {
            JobState::Queued => JobStateDto::Queued,
            JobState::Running => JobStateDto::Running,
            JobState::Pausing => JobStateDto::Pausing,
            JobState::Paused => JobStateDto::Paused,
            JobState::Cancelling => JobStateDto::Cancelling,
            JobState::Done => JobStateDto::Done,
            JobState::Failed => JobStateDto::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcomeDto {
    Completed,
    Cancelled,
    Failed { message: String },
}

impl From<JobOutcome> for JobOutcomeDto {
    fn from(outcome: JobOutcome) -> Self {
        match outcome {
            JobOutcome::Completed => JobOutcomeDto::Completed,
            JobOutcome::Cancelled => JobOutcomeDto::Cancelled,
            JobOutcome::Failed(message) => JobOutcomeDto::Failed { message },
        }
    }
}

/// The attach-time truth: every job the engine knows, in its current state.
#[derive(Debug, Clone)]
pub struct JobSnapshotDto {
    pub job_id: u64,
    pub kind: JobKindDto,
    pub connection_id: u64,
    pub name: String,
    pub state: JobStateDto,
    pub outcome: Option<JobOutcomeDto>,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub attempts: u32,
}

impl From<JobSnapshot> for JobSnapshotDto {
    fn from(s: JobSnapshot) -> Self {
        Self {
            job_id: s.id,
            kind: s.kind.into(),
            connection_id: s.connection_id,
            name: s.name,
            state: s.state.into(),
            outcome: s.outcome.map(JobOutcomeDto::from),
            bytes_total: s.bytes_total,
            bytes_done: s.bytes_done,
            attempts: s.attempts,
        }
    }
}

/// The event stream mirror — one variant per engine event, exact numbers
/// preserved (`u64` → Dart `BigInt`).
#[derive(Debug, Clone)]
pub enum TransferEventDto {
    Queued {
        job_id: u64,
        connection_id: u64,
        name: String,
        kind: JobKindDto,
    },
    StateChanged {
        job_id: u64,
        from: JobStateDto,
        to: JobStateDto,
    },
    Progress {
        job_id: u64,
        bytes_done: u64,
        bytes_total: u64,
    },
    RetryScheduled {
        job_id: u64,
        attempt: u32,
        delay_ms: u64,
        reason: String,
    },
    Completed {
        job_id: u64,
        outcome: JobOutcomeDto,
    },
    Failed {
        job_id: u64,
        error: String,
    },
}

impl From<TransferEvent> for TransferEventDto {
    fn from(event: TransferEvent) -> Self {
        match event {
            TransferEvent::Queued {
                job_id,
                connection_id,
                name,
                kind,
            } => TransferEventDto::Queued {
                job_id,
                connection_id,
                name,
                kind: kind.into(),
            },
            TransferEvent::StateChanged { job_id, from, to } => TransferEventDto::StateChanged {
                job_id,
                from: from.into(),
                to: to.into(),
            },
            TransferEvent::Progress {
                job_id,
                bytes_done,
                bytes_total,
            } => TransferEventDto::Progress {
                job_id,
                bytes_done,
                bytes_total,
            },
            TransferEvent::RetryScheduled {
                job_id,
                attempt,
                delay_ms,
                reason,
            } => TransferEventDto::RetryScheduled {
                job_id,
                attempt,
                delay_ms,
                reason,
            },
            TransferEvent::Completed { job_id, outcome } => TransferEventDto::Completed {
                job_id,
                outcome: outcome.into(),
            },
            TransferEvent::Failed { job_id, error } => TransferEventDto::Failed { job_id, error },
        }
    }
}

// --- taxonomy extension: enqueue errors are LOCAL, no server involved ---

impl From<EngineFacadeError> for BridgeError {
    fn from(err: EngineFacadeError) -> Self {
        match err {
            EngineFacadeError::UnknownConnection { connection_id } => BridgeError::Local {
                message: format!("connection {connection_id} is not attached to the engine"),
            },
            EngineFacadeError::Io { what } => BridgeError::Local {
                message: format!("local file error: {what}"),
            },
            EngineFacadeError::Plan { what } => BridgeError::Local {
                message: format!("part planning failed: {what}"),
            },
        }
    }
}

// --- tests ---

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::engine::{JobKind, JobOutcome, JobSnapshot, JobState, TransferEvent};

    fn snap() -> JobSnapshot {
        JobSnapshot {
            id: 7,
            kind: JobKind::Upload,
            connection_id: 2,
            name: "big.tar".into(),
            state: JobState::Running,
            outcome: None,
            bytes_total: 123_456_789,
            bytes_done: 42,
            attempts: 1,
        }
    }

    #[test]
    fn snapshot_dtos_mirror_core_field_for_field() {
        let dto = JobSnapshotDto::from(snap());
        assert_eq!(dto.job_id, 7);
        assert_eq!(dto.kind, JobKindDto::Upload);
        assert_eq!(dto.connection_id, 2);
        assert_eq!(dto.name, "big.tar");
        assert_eq!(dto.state, JobStateDto::Running);
        assert_eq!(dto.outcome, None);
        assert_eq!(dto.bytes_total, 123_456_789);
        assert_eq!(dto.bytes_done, 42);
        assert_eq!(dto.attempts, 1);
    }

    #[test]
    fn trash_kind_maps_to_trash_delete_dto() {
        let mut s = snap();
        s.kind = JobKind::TrashMove;
        assert_eq!(JobSnapshotDto::from(s).kind, JobKindDto::TrashDelete);
    }

    #[test]
    fn outcome_and_state_variants_map_1_to_1() {
        let mut s = snap();
        s.outcome = Some(JobOutcome::Failed("disk went away".into()));
        match JobSnapshotDto::from(s).outcome {
            Some(JobOutcomeDto::Failed { message }) => {
                assert_eq!(message, "disk went away");
            }
            other => panic!("expected Failed outcome, got {other:?}"),
        }
        for (core, dto) in [
            (JobState::Queued, JobStateDto::Queued),
            (JobState::Running, JobStateDto::Running),
            (JobState::Pausing, JobStateDto::Pausing),
            (JobState::Paused, JobStateDto::Paused),
            (JobState::Cancelling, JobStateDto::Cancelling),
            (JobState::Done, JobStateDto::Done),
            (JobState::Failed, JobStateDto::Failed),
        ] {
            assert_eq!(JobStateDto::from(core), dto);
        }
    }

    #[test]
    fn event_variants_map_1_to_1() {
        let queued = TransferEventDto::from(TransferEvent::Queued {
            job_id: 3,
            connection_id: 4,
            name: "n".into(),
            kind: JobKind::Download,
        });
        match queued {
            TransferEventDto::Queued {
                job_id,
                connection_id,
                name,
                kind,
            } => {
                assert_eq!((job_id, connection_id, name), (3, 4, "n".to_string()));
                assert_eq!(kind, JobKindDto::Download);
            }
            other => panic!("got {other:?}"),
        }
        match TransferEventDto::from(TransferEvent::Progress {
            job_id: 1,
            bytes_done: 9,
            bytes_total: 10,
        }) {
            TransferEventDto::Progress {
                job_id,
                bytes_done,
                bytes_total,
            } => assert_eq!((job_id, bytes_done, bytes_total), (1, 9, 10)),
            other => panic!("got {other:?}"),
        }
        match TransferEventDto::from(TransferEvent::RetryScheduled {
            job_id: 1,
            attempt: 2,
            delay_ms: 500,
            reason: "503".into(),
        }) {
            TransferEventDto::RetryScheduled {
                attempt, delay_ms, ..
            } => {
                assert_eq!((attempt, delay_ms), (2, 500))
            }
            other => panic!("got {other:?}"),
        }
        match TransferEventDto::from(TransferEvent::Completed {
            job_id: 5,
            outcome: JobOutcome::Cancelled,
        }) {
            TransferEventDto::Completed { job_id, outcome } => {
                assert_eq!(job_id, 5);
                assert_eq!(outcome, JobOutcomeDto::Cancelled);
            }
            other => panic!("got {other:?}"),
        }
        match TransferEventDto::from(TransferEvent::Failed {
            job_id: 5,
            error: "boom".into(),
        }) {
            TransferEventDto::Failed { job_id, error } => {
                assert_eq!((job_id, error), (5, "boom".to_string()))
            }
            other => panic!("got {other:?}"),
        }
    }

    #[test]
    fn facade_errors_become_local_taxonomy() {
        let e = BridgeError::from(EngineFacadeError::UnknownConnection { connection_id: 5 });
        assert!(matches!(e, BridgeError::Local { .. }));
        let e = BridgeError::from(EngineFacadeError::Io {
            what: "no such file".into(),
        });
        assert!(matches!(e, BridgeError::Local { .. }));
        let e = BridgeError::from(EngineFacadeError::Plan {
            what: "too many parts".into(),
        });
        assert!(matches!(e, BridgeError::Local { .. }));
    }
}
