//! Engine-owning facade (T012 slice 2) — D2's desktop host shape.
//!
//! The engine is a *service*, not a UI attachment: it lives in app-core,
//! runs on the process-global tokio runtime, and outlives any number of
//! Dart attach/detach cycles. Flutter (and later the CLI, T027) attach as
//! clients: register a session under an engine connection id, enqueue
//! transfers, subscribe to events. Detaching never touches job state.
//!
//! Standing laws:
//! 1. **ONE engine per process** ([`engine`] singleton), started on the ONE
//!    process runtime (`connection::runtime`). `EngineHandle::start` itself
//!    calls `tokio::spawn` — that only works inside a reactor context, so
//!    startup is funneled through `runtime().spawn` (plain FRB thread-pool
//!    calls have no reactor). The handoff escape: a channel that carries the
//!    handle out of the spawned task.
//! 2. **Planning is this facade's job, never the bridge's.** D1: the bridge
//!    imports app-core only; `b2_client::plan_large_parts` is therefore
//!    called HERE and the slice plan rides the spec into the engine.
//!    Part sizes come from the live auth snapshot (`storage_api()` is a
//!    local lock read — no wire call).
//! 3. **Subscriber detach = callback returns false.** The forwarding loop
//!    lives on the global runtime; a closed Dart stream makes `sink.add`
//!    error, the callback reports false, the task exits — engine untouched.
//! 4. **Event gaps self-heal**: on broadcast lag the loop skips ahead and
//!    the attached client re-fetches [`JobSnapshot`]s for truth (the engine
//!    owns snapshot-on-attach; this facade re-exports it).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use b2_client::session::B2Session;
use b2_client::types::auth::StorageApi;
use b2_client::types::files::ListFilesParams;

use crate::browse::BrowseError;
use crate::connection::{ConnectionError, runtime};
use crate::db::{ObjectCacheRow, shared_db};
use crate::engine::{
    Batch, BatchId, BatchKind, BatchSnapshot, BudgetConfig, Budgets, ConnectionId, DeleteTarget,
    EngineHandle, JobId, JobOutcome, JobSnapshot, JobSpec, JobState, PartSlice, PayloadSource,
    PersistedSpec, RetryPolicy, TransferEvent, spec_from_persisted, walk_directory,
};
use crate::transport::{Connections, TransportExecutor};
use crate::trash;
use crate::versions::{self, VersionListing};

/// Facade-level failures — everything that fails BEFORE a job exists.
/// Server errors happen later, through the engine's own taxonomy.
#[derive(Debug, Clone)]
pub enum EngineFacadeError {
    /// Job asked for a connection id that was never attached (caller bug).
    UnknownConnection { connection_id: ConnectionId },
    /// Local disk IO at enqueue time (source stat/read).
    Io { what: String },
    /// Large-part planning rejected the shape (size/part-count laws).
    Plan { what: String },
}

impl std::fmt::Display for EngineFacadeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EngineFacadeError::UnknownConnection { connection_id } => {
                write!(
                    f,
                    "connection {connection_id} is not attached to the engine"
                )
            }
            EngineFacadeError::Io { what } => write!(f, "local file error: {what}"),
            EngineFacadeError::Plan { what } => write!(f, "part planning failed: {what}"),
        }
    }
}

impl std::error::Error for EngineFacadeError {}

/// One-line rendering of the connection taxonomy for facade sentences (the
/// taxonomy itself stays structured; Display lives at API surfaces).
fn connection_error_text(err: &ConnectionError) -> String {
    match err {
        ConnectionError::B2 {
            status,
            code,
            message,
            ..
        } => format!("status {status} ({code}): {message}"),
        ConnectionError::Transport { message } => format!("transport: {message}"),
        ConnectionError::InvalidResponse { what } => format!("invalid response: {what}"),
    }
}

/// Destination path for one cached key: per-component `display_name_of`
/// mapping (the stored key stays verbatim — this is the download-side
/// sanitize leg of the T006/T014 mapping law). Collisions (distinct
/// keys that sanitize identically) get `-{n}` appended before the leaf
/// extension so every child lands on its OWN file.
fn mirror_path(
    destination_dir: &Path,
    rel: &str,
    taken: &mut std::collections::HashSet<String>,
) -> PathBuf {
    let rel_str = mirror_rel(rel, taken);
    let mut dest = destination_dir.to_path_buf();
    for seg in rel_str.split('/') {
        dest.push(seg);
    }
    dest
}

/// The RELATIVE half of the mirror law, string-formed so the T029 s3
/// preview and the enqueue walk share it verbatim: same walk order (cache
/// rows sort by key) produces the same `-{n}` numbering, so the dialog's
/// picture of a child's destination is always the path the engine writes.
fn mirror_rel(rel: &str, taken: &mut std::collections::HashSet<String>) -> String {
    let mut segments: Vec<String> = rel
        .split('/')
        .filter(|s| !s.is_empty())
        .map(crate::db::display_name_of)
        .collect();
    if segments.is_empty() {
        segments.push("unnamed".to_owned());
    }
    let join = |segments: &[String]| segments.join("/");
    let mut dest = join(&segments);
    if taken.contains(&dest) {
        // Collision: disambiguate the leaf with -1, -2, ... before the
        // extension (or at the end of an extensionless leaf).
        let leaf = segments.pop().expect("non-empty: unnamed fallback above");
        let mut n = 1usize;
        loop {
            let suffix = format!("-{n}");
            let candidate_leaf = match leaf.rfind('.') {
                Some(dot) if dot > 0 => format!("{}{}{}", &leaf[..dot], suffix, &leaf[dot..]),
                _ => format!("{leaf}{suffix}"),
            };
            let candidate = join(&[segments.clone(), vec![candidate_leaf]].concat());
            if !taken.contains(&candidate) {
                dest = candidate;
                break;
            }
            n += 1;
        }
    }
    taken.insert(dest.clone());
    dest
}

/// The next free `stem (N).ext` beside [path] — the Dart dialog's
/// nextFreeName law in rust form. T029 s3: planned directory downloads
/// save-as-new children mint HERE, frozen at the moment the engine takes
/// the job (the dialog's mint preview is display-only, so a name taken
/// between the dialog and the button never overwrites anything).
fn next_free_dest(path: PathBuf) -> PathBuf {
    let parent = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| Path::new(".").to_path_buf());
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned();
    let (stem, ext) = match file_name.rfind('.') {
        Some(0) | None => (file_name.as_str(), ""),
        Some(dot) => (&file_name[..dot], &file_name[dot..]),
    };
    let mut i = 1usize;
    loop {
        let candidate = parent.join(format!("{stem} ({i}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
        i += 1;
    }
}

/// The leaf of [rel] replaced by [leaf] — the directory part kept
/// verbatim (same shape as the T016 4b renames leaf override).
fn rel_with_leaf(rel: &str, leaf: &str) -> String {
    match rel.rfind('/') {
        Some(slash) => format!("{}/{}", &rel[..slash], leaf),
        None => leaf.to_owned(),
    }
}

/// T029 s3 — one child's fate in a planned directory download, decided
/// in the dialog BEFORE any engine job exists (the enqueue-time gate law).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryChildAction {
    Download,
    Skip,
    SaveAsNew,
    Overwrite,
}

/// T029 s3 — the dialog's picture of a planned subtree: nothing hashed,
/// nothing written, no destination required.
#[derive(Debug, Clone)]
pub struct DirectoryDownloadPreview {
    pub children: Vec<DirectoryDownloadPreviewChild>,
}

/// One planned child. `rel_path` is the mirrored destination relative to
/// the chosen folder under the SAME law the enqueue walk applies, so
/// client-side existence checks on `destination + rel_path` see exactly
/// what the engine will write.
#[derive(Debug, Clone)]
pub struct DirectoryDownloadPreviewChild {
    pub original_key: String,
    pub rel_path: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_sha1: String,
}

/// T029 s3 — what a planned directory download produced.
#[derive(Debug, Clone)]
pub struct DirectoryDownloadOutcome {
    /// None when every child was skipped: no batch exists, no rows.
    pub batch_id: Option<BatchId>,
    pub queued: u64,
    pub skipped: u64,
}

/// A running engine bound to its live connection registry.
pub struct TransferEngine {
    inner: EngineHandle<TransportExecutor>,
    connections: Arc<Connections>,
    next_connection_id: AtomicU64,
    /// Batch registry (T015): directory fan-outs group child job ids; the
    /// aggregate is derived from live snapshots on read, never stored.
    batches: Mutex<HashMap<BatchId, Batch>>,
    next_batch_id: AtomicU64,
}

/// Rehydrate (and repair) the persisted batch registry at boot (T016 slice
/// 3): the engine's batch map is in-memory only, and a folder move's
/// grouping is NOT derivable after a process death — children that were
/// queued-but-unclaimed never became durable (fresh-boot law), and settled
/// children leave only a history row. So the registry persists the batch's
/// identity and each child's originating spec, and this boot pass re-enqueues
/// every child that neither lives (a recovered shell is a live paused job),
/// nor settled (history row). Without it a killed folder move would silently
/// shrink — AND the derived batch snapshot would count the missing children
/// as done, a lying end state.
fn boot_batch_registry(
    inner: &EngineHandle<TransportExecutor>,
    recovery: bool,
) -> (HashMap<BatchId, Batch>, u64) {
    let rows = match shared_db().with_sql(|db| db.list_transfer_batches()) {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!("batch registry: load failed loud: {e}");
            return (HashMap::new(), 1);
        }
    };
    let mut batches = HashMap::new();
    let mut max_id = 0u64;
    for row in rows {
        max_id = max_id.max(row.batch_id);
        let kind = match BatchKind::from_key(&row.kind) {
            Some(kind) => kind,
            None => {
                eprintln!(
                    "batch registry: batch {} has unknown kind '{}' — dropped loud",
                    row.batch_id, row.kind
                );
                continue;
            }
        };
        let mut repaired: Vec<(u64, String)> = Vec::with_capacity(row.children.len());
        let mut changed = false;
        for (job_id, spec_json) in row.children {
            // The settled truth lives in the history row, not the ledger
            // (ledger holds no settled jobs). Read it BEFORE deciding the
            // branch — recovery repairs the row verbatim when it exists,
            // never re-enqueues a settled child.
            let settled = matches!(
                shared_db().with_sql(|db| db.history_record(job_id)),
                Ok(Some(_))
            );
            if inner.snapshot(job_id).is_some() || settled {
                // Leg W gap fix (recovery boots only): a fresh process
                // rehydrates ledger shells only — settled children had no
                // in-memory record, so the batch VIEW silently shrank
                // (registry intact, view a lie). Adopt the settled child
                // from the persisted spec + the history outcome so the
                // view obeys the slice-3 law (nothing silently shrinks).
                // Hostless engines (recover=false) stay db-free — their
                // history sink is not the shared db, so its rows are none
                // of their view's business.
                if settled && recovery && inner.snapshot(job_id).is_none() {
                    const DROP_LOUD: &str = "spec unreadable — child dropped loud";
                    let adopted = serde_json::from_str::<PersistedSpec>(&spec_json)
                        .ok()
                        .and_then(|persisted| spec_from_persisted(&persisted).ok());
                    match adopted {
                        Some(spec) => match shared_db().with_sql(|db| db.history_record(job_id)) {
                            Ok(Some(rec)) => {
                                let outcome = match rec.outcome.as_str() {
                                    "completed" => JobOutcome::Completed,
                                    "cancelled" => JobOutcome::Cancelled,
                                    other => JobOutcome::Failed(
                                        rec.error
                                            .clone()
                                            .unwrap_or_else(|| format!("settled as {other}")),
                                    ),
                                };
                                inner.adopt_settled(job_id, spec, outcome, rec.total_bytes);
                            }
                            Ok(None) => unreachable!("settled checked above"),
                            Err(e) => eprintln!(
                                "batch registry: batch {} child {job_id} history read failed loud: {e} — child dropped loud",
                                row.batch_id
                            ),
                        },
                        None => eprintln!(
                            "batch registry: batch {} child {job_id} {DROP_LOUD}",
                            row.batch_id
                        ),
                    }
                }
                repaired.push((job_id, spec_json.clone()));
                continue;
            }
            // Never claimed, never settled, never durable: re-enqueue from
            // the persisted spec under a fresh job id. The safe direction
            // (D5): a move re-run just copies again — its delete still rides
            // the re-run copy, so no re-delete can ever fire on a moved
            // source.
            changed = true;
            let spec = serde_json::from_str::<PersistedSpec>(&spec_json)
                .ok()
                .and_then(|persisted| spec_from_persisted(&persisted).ok());
            match spec {
                Some(spec) => {
                    let fresh = inner.enqueue(spec);
                    eprintln!(
                        "batch registry: batch {} child {job_id} never became durable — \
                         re-enqueued as job {fresh}",
                        row.batch_id
                    );
                    repaired.push((fresh, spec_json));
                }
                None => eprintln!(
                    "batch registry: batch {} child {job_id} spec unreadable — child dropped loud",
                    row.batch_id
                ),
            }
        }
        let ids: Vec<JobId> = repaired.iter().map(|(id, _)| *id).collect();
        batches.insert(
            row.batch_id,
            Batch {
                id: row.batch_id,
                kind,
                name: row.name.clone(),
                children: ids,
                root: row.root.clone(),
                key_prefix: row.key_prefix.clone(),
                skipped: row
                    .skipped
                    .iter()
                    .map(|(rel, len)| crate::engine::SkippedChild {
                        rel_path: rel.clone(),
                        content_length: *len,
                    })
                    .collect(),
            },
        );
        if changed {
            let record = crate::db::BatchRecord {
                batch_id: row.batch_id,
                kind: row.kind.clone(),
                name: row.name.clone(),
                root: row.root.clone(),
                key_prefix: row.key_prefix.clone(),
                children: repaired,
                skipped: row.skipped.clone(),
            };
            if let Err(e) = shared_db().with_sql(|db| db.upsert_transfer_batch(&record)) {
                eprintln!(
                    "batch registry: repair-write of batch {} failed loud: {e}",
                    row.batch_id
                );
            }
        }
    }
    (batches, max_id + 1)
}

impl TransferEngine {
    /// Start an engine on the process-global runtime. Public (tests, future
    /// hosts) but most consumers want the [`engine`] singleton. History
    /// defaults to the no-op sink — DB-free hostless engines.
    pub fn spawn(retry: RetryPolicy, budgets: BudgetConfig, event_capacity: usize) -> Arc<Self> {
        Self::spawn_with_history(
            retry,
            budgets,
            event_capacity,
            Arc::new(crate::engine::NoopHistory),
        )
    }

    /// Start with explicit sinks — the app singleton wires the shared-db
    /// pair so settled jobs land in `transfer_history` and T011's durable
    /// checkpoints (ledger row + payload shell) ride the same database.
    pub fn spawn_with_sinks(
        retry: RetryPolicy,
        budgets: BudgetConfig,
        event_capacity: usize,
        history: std::sync::Arc<dyn crate::engine::TransferHistory>,
        checkpoints: std::sync::Arc<dyn crate::engine::CheckpointSink>,
        recover: bool,
    ) -> Arc<Self> {
        // Test isolation (T016 slice 3): every facade boot rehydrates the
        // batch registry from the shared db, so the redirect must precede
        // the FIRST shared-db open. Dead in release builds.
        #[cfg(test)]
        crate::test_support::test_data_dir();
        let connections = Arc::new(Connections::new());
        let executor = TransportExecutor::new(Arc::clone(&connections));
        // EngineHandle boot needs a reactor context for its tokio::spawn —
        // boot it inside the global runtime and hand the handle back
        // through a channel (the spawned task ends immediately; the
        // engine's own tasks keep the runtime alive).
        let (tx, rx) = mpsc::channel::<(
            EngineHandle<TransportExecutor>,
            HashMap<BatchId, Batch>,
            u64,
        )>();
        runtime().spawn(async move {
            // D2 (T011): the headless engine's durability contract — a fresh
            // boot NEVER scans (queued-but-unclaimed work was never
            // durable); an app boot SCANS the ledger so unfinished work
            // reappears, resumable, before any client attaches.
            let (ret, engine_boot) = if recover {
                let (ret, outcomes) = EngineHandle::recover_durable(
                    executor,
                    Budgets::new(budgets),
                    retry,
                    event_capacity,
                    history,
                    checkpoints,
                );
                for outcome in &outcomes {
                    if let crate::engine::RecoveryAction::Interrupted { reason } = &outcome.action {
                        eprintln!(
                            "engine recovery: interrupted job {} — {reason}",
                            outcome.job_id
                        );
                    }
                }
                (ret, outcomes)
            } else {
                (
                    EngineHandle::start_durable(
                        executor,
                        Budgets::new(budgets),
                        retry,
                        event_capacity,
                        history,
                        checkpoints,
                    ),
                    Vec::new(),
                )
            };
            let _ = engine_boot;
            // The batch registry is in-memory ONLY in the engine — the
            // facade rehydrates + repairs it from the persisted rows (T016
            // slice 3) before the handle is handed out.
            let (batches, next_batch_id) = boot_batch_registry(&ret, recover);
            let _ = tx.send((ret, batches, next_batch_id));
        });
        let (inner, batches, next_batch_id) =
            rx.recv().expect("engine boot task must send its handle");
        Arc::new(Self {
            inner,
            connections,
            next_connection_id: AtomicU64::new(1),
            batches: Mutex::new(batches),
            next_batch_id: AtomicU64::new(next_batch_id),
        })
    }

    /// Start with an explicit history sink (no checkpoints — T010 tests).
    pub fn spawn_with_history(
        retry: RetryPolicy,
        budgets: BudgetConfig,
        event_capacity: usize,
        history: std::sync::Arc<dyn crate::engine::TransferHistory>,
    ) -> Arc<Self> {
        Self::spawn_with_sinks(
            retry,
            budgets,
            event_capacity,
            history,
            std::sync::Arc::new(crate::engine::NoopCheckpoints),
            false,
        )
    }

    /// Register a live session under a fresh engine connection id. The
    /// engine and the shell's synchronous facade can ride the SAME session
    /// (re-auth lands once); detaching later only removes the engine's view.
    ///
    /// T011 slice 2: attaching is also the sweep's trigger — a recovery scan
    /// cannot reconcile server state (no session at boot), so parked targets
    /// sweep here against the freshly attached session. Spawn-on-runtime:
    /// attach may run on a non-reactor caller thread (plain connect path).
    pub fn attach_session(&self, session: Arc<B2Session>) -> ConnectionId {
        let id = self.next_connection_id.fetch_add(1, Ordering::SeqCst);
        self.connections.register(id, session);
        let engine = self.inner.clone();
        runtime().spawn(async move {
            engine.recovery_reconcile(id).await;
        });
        id
    }

    /// Remove an engine connection's registration. In-flight jobs on it will
    /// fail loud on resolve (InvalidResponse — never retried) — detaching a
    /// connection is a deliberate operator action, not a UI gesture.
    pub fn detach_session(&self, connection_id: ConnectionId) -> Option<Arc<B2Session>> {
        self.connections.unregister(connection_id)
    }

    /// Enqueue a whole-file upload. Part planning happens here (law 2):
    /// files above the account's `recommended_part_size` get a contiguous
    /// `PartSlice` plan; smaller files go as single-payload uploads.
    ///
    /// `expected_sha1` is optional: the small-file path verifies the server-
    /// acked digest against the engine-side read regardless; for large files
    /// it is the caller-side baseline that closes the mid-flow mutation hole
    /// (T004). The facade does NOT pre-digest the file (that would be a full
    /// extra read); callers who have the digest pass it, everyone relies on
    /// the per-part acked digests + server finish receipt.
    pub fn enqueue_upload_file(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        file_name: String,
        content_type: String,
        source_path: impl AsRef<Path>,
        expected_sha1: Option<String>,
    ) -> Result<JobId, EngineFacadeError> {
        let source_path = source_path.as_ref();
        // Auth snapshot is a local lock read — no wire call, no block_on.
        let session = self
            .connections
            .session(connection_id)
            .ok_or(EngineFacadeError::UnknownConnection { connection_id })?;
        let storage = runtime().block_on(session.storage_api());
        let spec = Self::spec_for_upload(
            &storage,
            connection_id,
            &bucket_id,
            file_name,
            content_type,
            source_path,
            expected_sha1,
        )?;
        Ok(self.inner.enqueue(spec))
    }

    /// The upload spec builder, split out so directory fan-out (T015) can
    /// plan every child against ONE auth snapshot instead of re-reading it
    /// per file.
    fn spec_for_upload(
        storage: &StorageApi,
        connection_id: ConnectionId,
        bucket_id: &str,
        file_name: String,
        content_type: String,
        source_path: &Path,
        expected_sha1: Option<String>,
    ) -> Result<JobSpec, EngineFacadeError> {
        let size = std::fs::metadata(source_path)
            .map_err(|e| EngineFacadeError::Io {
                what: format!("{}: {e}", source_path.display()),
            })?
            .len();
        let spec = if size <= storage.recommended_part_size {
            JobSpec::Upload {
                connection_id,
                bucket_id: bucket_id.to_owned(),
                file_name,
                content_type,
                source: PayloadSource::File(source_path.to_path_buf()),
                expected_sha1,
            }
        } else {
            let plan = Self::plan_for(
                size,
                storage.recommended_part_size,
                storage.absolute_minimum_part_size,
            )?;
            JobSpec::UploadLarge {
                connection_id,
                bucket_id: bucket_id.to_owned(),
                file_name,
                content_type,
                source: PayloadSource::File(source_path.to_path_buf()),
                plan: plan.into(),
                expected_sha1,
            }
        };
        Ok(spec)
    }

    /// Enqueue a download of one file version. `expected_sha1` comes from
    /// the listing (the engine compares it against the received payload and
    /// fails loud on drift); `destination: Some(path)` persists after
    /// integrity, `None` keeps the bytes in the receipt (memory). The
    /// `bucket_id` rides metadata into the history row (the wire op goes by
    /// `file_id` alone).
    pub fn enqueue_download(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        file_id: String,
        file_name: String,
        expected_sha1: String,
        destination: Option<PathBuf>,
    ) -> Result<JobId, EngineFacadeError> {
        if self.connections.session(connection_id).is_none() {
            return Err(EngineFacadeError::UnknownConnection { connection_id });
        }
        Ok(self.inner.enqueue(JobSpec::Download {
            connection_id,
            bucket_id,
            file_id,
            file_name,
            expected_sha1,
            destination,
        }))
    }

    // --- directory fan-out (T015): batches over normal jobs ---------------

    /// Enqueue a whole directory upload: walk the local tree (files only,
    /// sorted, symlinks skipped, permission errors LOUD), then fan out one
    /// normal child job per file under `key_prefix` ("" = bucket root).
    /// Part planning uses ONE auth snapshot for the whole batch.
    ///
    /// Children are engine jobs as always — pause/resume/cancel per child,
    /// T011 checkpoints per child; [`Self::batch_*`] fns drive the group.
    /// Partial failure keeps completed parts by construction: an empty
    /// source dir fails loud here; a mid-batch failure fails loudly per
    /// child and [`Self::retry_batch_failed`] requeues ONLY the failed ones.
    pub fn enqueue_upload_directory(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        source_dir: impl AsRef<Path>,
        key_prefix: &str,
    ) -> Result<BatchId, EngineFacadeError> {
        let source_dir = source_dir.as_ref();
        let files = walk_directory(source_dir)?;
        if files.is_empty() {
            return Err(EngineFacadeError::Plan {
                what: format!("{}: nothing to upload", source_dir.display()),
            });
        }
        let session = self
            .connections
            .session(connection_id)
            .ok_or(EngineFacadeError::UnknownConnection { connection_id })?;
        let storage = runtime().block_on(session.storage_api());
        let mut planned: Vec<JobSpec> = Vec::with_capacity(files.len());
        for file in &files {
            let spec = Self::spec_for_upload(
                &storage,
                connection_id,
                &bucket_id,
                // The remote key = key_prefix + the relative path (folders
                // are key prefixes, T014 law). The prefix rides EVERY child
                // — leaving it off sent a whole directory to the bucket root
                // (Tier-B leg finding 2026-12-08: `t016-copy-live/` came back
                // empty; five bare keys sat at the root). Same join shape as
                // the copy/move fan-out: the caller's prefix carries its own
                // trailing slash; "" stays the bucket root.
                format!("{key_prefix}{}", file.rel_key),
                crate::engine::AUTO_CONTENT_TYPE.to_owned(),
                &file.abs,
                None,
            )?;
            planned.push(spec);
        }
        // Plan-then-fire (T016 slice 3 half-batch law): every child is
        // planned before any is enqueued — a plan failure must leave no
        // half-registered batch behind.
        let children = planned
            .into_iter()
            .map(|spec| {
                let id = self.inner.enqueue(spec.clone());
                (id, spec)
            })
            .collect();
        self.register_batch(
            BatchKind::DirectoryUpload,
            format!(
                "{} → {}:{}{}",
                source_dir.display(),
                bucket_id,
                key_prefix,
                if key_prefix.is_empty() {
                    ""
                } else {
                    " (new prefix)"
                }
            ),
            children,
            source_dir.display().to_string(),
            key_prefix.to_owned(),
            Vec::new(),
        )
    }

    /// T029 s3 — the dialog's planning surface: the cached subtree under
    /// `key_prefix` as the enqueue walk would map it (same `mirror_rel`
    /// law, same ORDER BY, so rel paths here are the destinations the
    /// engine writes), with no destination needed, no directories created
    /// and no hashing — destination-relative local facts are computed
    /// client-side per chosen folder at the gate.
    pub fn preview_download_directory(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
    ) -> Result<DirectoryDownloadPreview, EngineFacadeError> {
        if self.connections.session(connection_id).is_none() {
            return Err(EngineFacadeError::UnknownConnection { connection_id });
        }
        let rows: Vec<ObjectCacheRow> = shared_db()
            .with(|db| db.list_objects_under_prefix(&bucket_id, key_prefix))
            .map_err(|e| EngineFacadeError::Io {
                what: format!("cache read for download preview: {e}"),
            })?;
        let mut taken = std::collections::HashSet::new();
        let children = rows
            .iter()
            .map(|row| {
                let rel = row
                    .original_key
                    .strip_prefix(key_prefix)
                    .unwrap_or(&row.original_key);
                DirectoryDownloadPreviewChild {
                    original_key: row.original_key.clone(),
                    rel_path: mirror_rel(rel, &mut taken),
                    file_id: row.file_id.clone(),
                    content_length: row.content_length,
                    content_sha1: row.content_sha1.clone(),
                }
            })
            .collect();
        Ok(DirectoryDownloadPreview { children })
    }

    /// Enqueue a directory download from the CACHE under `key_prefix`
    /// ("what you see is what downloads" — T014's view is the pick set; a
    /// remotely-deleted key still downloads-or-fails-loud per child).
    /// Destination paths mirror the relative keys, each path component
    /// mapped through the T006 `display_name_of` law (NFC + Windows-safe;
    /// the ORIGINAL key rides the job for transfer truth) with a numeric
    /// suffix on sanitize collisions — two distinct keys never collapse
    /// onto one destination file.
    pub fn enqueue_download_directory(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
        destination_dir: impl AsRef<Path>,
    ) -> Result<BatchId, EngineFacadeError> {
        let outcome = self.enqueue_download_directory_inner(
            connection_id,
            bucket_id,
            key_prefix,
            destination_dir,
            None,
        )?;
        Ok(outcome
            .batch_id
            .expect("legacy walk keeps the empty-cache refusal: it enqueues nonempty"))
    }

    /// T029 s3 — the PLANNED directory download: the dialog decided every
    /// child before this call (the enqueue-time gate law), so the walk is
    /// decisions-only here. Skipped children enqueue nothing, write
    /// nothing and register no job row (slice 4 honesty: their count rides
    /// the batch name — "N skipped (already had them)"); save-as-new
    /// re-mints the next free `name (N).ext` here, frozen at enqueue (the
    /// dialog's mint preview is display-only). A walked key without a
    /// decision fails loud — the view changed mid-dialog, nothing
    /// enqueues, the dialog must be reopened.
    pub fn enqueue_download_directory_planned(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
        destination_dir: impl AsRef<Path>,
        decisions: &std::collections::HashMap<String, DirectoryChildAction>,
    ) -> Result<DirectoryDownloadOutcome, EngineFacadeError> {
        self.enqueue_download_directory_inner(
            connection_id,
            bucket_id,
            key_prefix,
            destination_dir,
            Some(decisions),
        )
    }

    fn enqueue_download_directory_inner(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
        destination_dir: impl AsRef<Path>,
        decisions: Option<&std::collections::HashMap<String, DirectoryChildAction>>,
    ) -> Result<DirectoryDownloadOutcome, EngineFacadeError> {
        let destination_dir = destination_dir.as_ref();
        if self.connections.session(connection_id).is_none() {
            return Err(EngineFacadeError::UnknownConnection { connection_id });
        }
        let rows: Vec<ObjectCacheRow> = shared_db()
            .with(|db| db.list_objects_under_prefix(&bucket_id, key_prefix))
            .map_err(|e| EngineFacadeError::Io {
                what: format!("cache read for download fan-out: {e}"),
            })?;
        if rows.is_empty() {
            return Err(EngineFacadeError::Plan {
                what: format!(
                    "{}:{} — nothing cached to download (browse the folder first)",
                    bucket_id, key_prefix
                ),
            });
        }
        // Plan-then-fire (T016 slice 3 half-batch law). Destination prep
        // (mirror paths + parent dirs) is pure planning — it must finish for
        // EVERY child before any is enqueued, so a plan/prepare failure
        // leaves nothing enqueued and no batch id is ever handed out.
        let mut planned: Vec<JobSpec> = Vec::with_capacity(rows.len());
        let mut taken: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut skipped: u64 = 0;
        let mut skipped_children: Vec<crate::engine::SkippedChild> = Vec::new();
        for row in &rows {
            let rel = row
                .original_key
                .strip_prefix(key_prefix)
                .unwrap_or(&row.original_key);
            // The planned call must decide EVERY walked key: the dialog did
            // its own walk an instant ago, so a gap means the pick set moved
            // mid-dialog and the decision was never made.
            let action = match decisions {
                None => DirectoryChildAction::Download,
                Some(map) => match map.get(row.original_key.as_str()) {
                    Some(action) => *action,
                    None => {
                        return Err(EngineFacadeError::Plan {
                            what: format!(
                                "{} — the folder view changed while you were deciding \
                                 (\"{}\" has no decision). Reopen the dialog.",
                                destination_dir.display(),
                                row.original_key
                            ),
                        });
                    }
                },
            };
            if action == DirectoryChildAction::Skip {
                // Slice 4 honesty: a skipped child enqueues nothing, writes
                // nothing and registers no job row — its count rides the
                // batch name and its per-child identity rides the batch
                // record (the Transfers view names exactly what was skipped).
                skipped += 1;
                skipped_children.push(crate::engine::SkippedChild {
                    rel_path: rel.to_owned(),
                    content_length: row.content_length,
                });
                continue;
            }
            let dest = mirror_path(destination_dir, rel, &mut taken);
            let dest = match action {
                DirectoryChildAction::SaveAsNew => next_free_dest(dest.clone()),
                _ => dest,
            };
            // The minted name takes the walk's taken set too: a distinct
            // remote key literally named "a (1).txt" must never land on a
            // minted child's path.
            if action == DirectoryChildAction::SaveAsNew {
                taken.insert(rel_with_leaf(
                    rel,
                    dest.file_name().and_then(|n| n.to_str()).unwrap_or(rel),
                ));
            }
            // The job's display name is the minted LOCAL name for
            // save-as-new children — the transfer view tells the truth
            // about what will appear on disk.
            let file_name = match action {
                DirectoryChildAction::SaveAsNew => rel_with_leaf(
                    rel,
                    dest.file_name().and_then(|n| n.to_str()).unwrap_or(rel),
                ),
                _ => row.original_key.clone(),
            };
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| EngineFacadeError::Io {
                    what: format!("{}: {e}", parent.display()),
                })?;
            }
            planned.push(JobSpec::Download {
                connection_id,
                bucket_id: bucket_id.clone(),
                file_id: row.file_id.clone(),
                file_name,
                expected_sha1: row.content_sha1.clone(),
                destination: Some(dest),
            });
        }
        if planned.is_empty() {
            return Ok(DirectoryDownloadOutcome {
                batch_id: None,
                queued: 0,
                skipped,
            });
        }
        let children = planned
            .into_iter()
            .map(|spec| {
                let id = self.inner.enqueue(spec.clone());
                (id, spec)
            })
            .collect();
        let mut name = format!(
            "{}:{} → {}",
            bucket_id,
            key_prefix,
            destination_dir.display()
        );
        if skipped > 0 {
            name.push_str(&format!(" · {skipped} skipped (already had them)"));
        }
        let batch_id = self.register_batch(
            BatchKind::DirectoryDownload,
            name,
            children,
            destination_dir.display().to_string(),
            key_prefix.to_owned(),
            skipped_children,
        )?;
        Ok(DirectoryDownloadOutcome {
            batch_id: Some(batch_id),
            queued: rows.len() as u64 - skipped,
            skipped,
        })
    }

    /// Server-side single-file copy (T016). The copy does not move bytes
    /// through the app — `spec.bytes_total()` rides the cache-listed length
    /// for display only. Ids come from the freshness-scoped cache walk
    /// (T014); the engine retries on token rot, not staleness.
    pub fn enqueue_copy_file(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
    ) -> Result<JobId, EngineFacadeError> {
        self.enqueue_copy_move_inner(
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            false,
        )
    }

    /// Server-side rename = copy + keep the source version (version
    /// accumulation law D5: the old name keeps its history; nothing is
    /// deleted). Overwrite into an existing destination name accumulates a
    /// new version too — the confirm layer owns the "what you asked" copy.
    pub fn enqueue_rename_file(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
    ) -> Result<JobId, EngineFacadeError> {
        self.enqueue_copy_move_inner(
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            false,
        )
    }

    /// Server-side move of ONE file to another key prefix = copy + delete
    /// the source version, sequenced inside one `CopyMove` job (the delete
    /// leg stages only after the copy receipt is absorbed; recovery always
    /// restarts at the copy — data-loss toward MORE copies, never fewer).
    pub fn enqueue_move_file(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
    ) -> Result<JobId, EngineFacadeError> {
        self.enqueue_copy_move_inner(
            connection_id,
            bucket_id,
            source_file_id,
            source_file_name,
            dest_file_name,
            true,
        )
    }

    fn cached_row_for(bucket_id: &str, key: &str) -> Result<ObjectCacheRow, EngineFacadeError> {
        // T016 cache-drop law (user decision 2026-12-06, option A): the
        // cache is browse-owned — the engine NEVER writes rows at settle;
        // completed moves/per-deletes leave §12's freshness walk to
        // reconcile. The enqueue-side guard is therefore freshness, not
        // mere row existence: outside the [`crate::browse::LISTING_TTL`]
        // window, a row may point at a version the delete leg already
        // removed — refuse loud and steer to a re-list instead of firing
        // wire calls at ghosts (a completed move/rename/per-delete makes
        // every row under the bucket possibly-ghost; T017 verbs are immune
        // — they walk the LIVE stack, never this cache).
        let fresh = shared_db()
            .with_sql(|db| {
                Ok(crate::browse::listing_is_fresh(
                    db,
                    bucket_id,
                    std::time::SystemTime::now(),
                ))
            })
            .map_err(|e| EngineFacadeError::Io {
                what: format!("freshness read for copy/move: {e}"),
            })?;
        if !fresh {
            return Err(EngineFacadeError::Plan {
                what: format!(
                    "{bucket_id}:{key} — its listing is stale (older than the freshness window,\
                     or never walked); browse the folder again, then retry"
                ),
            });
        }
        shared_db()
            .with(|db| db.list_objects_under_prefix(bucket_id, key))
            .map_err(|e| EngineFacadeError::Io {
                what: format!("cache read for copy/move: {e}"),
            })?
            .into_iter()
            .find(|row| row.original_key == key)
            .ok_or_else(|| EngineFacadeError::Plan {
                what: format!(
                    "{bucket_id}:{key} — not in the browse cache (browse the folder first)"
                ),
            })
    }

    fn enqueue_copy_move_inner(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        source_file_id: String,
        source_file_name: String,
        dest_file_name: String,
        delete_source: bool,
    ) -> Result<JobId, EngineFacadeError> {
        let session = self
            .connections
            .session(connection_id)
            .ok_or(EngineFacadeError::UnknownConnection { connection_id })?;
        // Cache-listed truth for verification + display (secret = digest law):
        let listed = Self::cached_row_for(&bucket_id, &source_file_name)?;
        // Auth snapshot is a local lock read — no wire call, no block_on.
        let storage = runtime().block_on(session.storage_api());
        let spec = Self::copy_spec_from_row(
            connection_id,
            &bucket_id,
            source_file_id,
            dest_file_name,
            delete_source,
            &listed,
            &storage,
            None,
        )?;
        Ok(self.inner.enqueue(spec))
    }

    /// The copy/move primitive routed by the row's CACHED length: ≤ 5 GB
    /// rides ONE `b2_copy_file` call (`CopyMove`, slice 1); anything above
    /// the server's single-call copy ceiling rides the sliced multi-part
    /// copy (`CopyLarge`, slice 2): a started destination large file filled
    /// by `b2_copy_part` range calls, every slice ≤ the ceiling by
    /// construction (the recommended part size is clamped to the ceiling
    /// before planning — that clamp also makes `TooSmall` impossible for
    /// any > ceiling file, since a > ceiling source is then strictly above
    /// the effective recommendation).
    #[allow(clippy::too_many_arguments)] // one row → both copy kinds; each arg is load-bearing
    fn copy_spec_from_row(
        connection_id: ConnectionId,
        bucket_id: &str,
        source_file_id: String,
        dest_file_name: String,
        delete_source: bool,
        listed: &ObjectCacheRow,
        storage: &StorageApi,
        source_file_name_override: Option<String>,
    ) -> Result<JobSpec, EngineFacadeError> {
        if listed.content_length <= versions::MAX_COPY_FILE_BYTES {
            Ok(JobSpec::CopyMove {
                connection_id,
                bucket_id: bucket_id.to_owned(),
                source_file_id,
                source_file_name: source_file_name_override
                    .unwrap_or_else(|| listed.original_key.clone()),
                dest_file_name,
                delete_source,
                expected_sha1: Some(listed.content_sha1.clone()),
                expected_bytes: Some(listed.content_length),
            })
        } else {
            let rec = storage
                .recommended_part_size
                .min(versions::MAX_COPY_FILE_BYTES);
            let plan = Self::plan_for(
                listed.content_length,
                rec,
                storage.absolute_minimum_part_size,
            )?;
            Ok(JobSpec::CopyLarge {
                connection_id,
                bucket_id: bucket_id.to_owned(),
                source_file_id,
                // The move's delete leg and history rows name the source
                // by its wire key; cached rows agree (freshness gate), but
                // a live-walk caller may pin a different spelling.
                source_file_name: source_file_name_override
                    .unwrap_or_else(|| listed.original_key.clone()),
                dest_file_name,
                // Part copies inherit the destination's declared type —
                // the dest large file keeps the source's own.
                content_type: listed.content_type.clone(),
                delete_source,
                plan: plan.into(),
                expected_bytes: listed.content_length,
            })
        }
    }

    /// Live versions walk over the engine-owned registry session (T017
    /// slice 2 plumbing): the SAME walk law the bridge's history endpoint
    /// uses (prefix = key, honest page cap), but the ENQUEUE side walks
    /// too — restore/perm-delete plan from the LIVE stack, not a possibly
    /// stale cache. Failures fold into `Plan`: this is enqueue-time
    /// planning, and the sentence carries the wire reason verbatim.
    fn versions_walk(
        &self,
        connection_id: ConnectionId,
        bucket_id: &str,
        key: &str,
    ) -> Result<VersionListing, EngineFacadeError> {
        let Some(session) = self.connections.session(connection_id) else {
            return Err(EngineFacadeError::UnknownConnection { connection_id });
        };
        let bucket = bucket_id.to_owned();
        let key_fetch = key.to_owned();
        versions::list_versions_for_key(key, |start_name, start_id| {
            let params = ListFilesParams {
                start_file_name: start_name,
                start_file_id: start_id,
                max_file_count: Some(versions::PAGE_SIZE),
                prefix: Some(key_fetch.clone()),
            };
            let resp = runtime()
                .block_on(session.list_file_versions(&bucket, &params))
                .map_err(ConnectionError::from)
                .map_err(BrowseError::from)?;
            Ok(versions::VersionsPage {
                entries: resp
                    .files
                    .into_iter()
                    .map(|f| versions::VersionEntry {
                        file_id: f.file_id,
                        key: f.file_name,
                        content_length: f.content_length,
                        content_sha1: f.content_sha1,
                        content_type: f.content_type,
                        upload_timestamp: f.upload_timestamp,
                        // `FileInfo.action` is the delete-marker AND the
                        // large-file `start` tell on versions receipts.
                        action: f.action,
                    })
                    .collect(),
                next_file_name: resp.next_file_name,
                next_file_id: resp.next_file_id,
            })
        })
        .map_err(|e| EngineFacadeError::Plan {
            what: format!("versions walk for {bucket_id}:{key}: {e}"),
        })
    }

    /// Restore ONE version of `key` (T017 slice 2): a CopyMove PURE-COPY
    /// engine job (`delete_source = false`) copying the pinned version id
    /// back onto the key's own name. Accumulation law: the restored
    /// content stacks as the newest head — no delete leg, ever (the
    /// "drop newer version?" idea was rejected as D5 data loss: deleting
    /// the previous head would DESTROY content, not restore it).
    /// Integrity rides T016's copy-receipt verify with sha1 + bytes from
    /// the LIVE walk row. Markers/`start` rows and >5 GB versions refuse
    /// loud BEFORE any job exists.
    pub fn enqueue_restore_version(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key: String,
        version_file_id: String,
    ) -> Result<JobId, EngineFacadeError> {
        let listing = self.versions_walk(connection_id, &bucket_id, &key)?;
        let row = versions::restore_target(&listing, &version_file_id).map_err(|e| {
            EngineFacadeError::Plan {
                what: e.sentence(&key),
            }
        })?;
        let spec = JobSpec::CopyMove {
            connection_id,
            bucket_id,
            source_file_id: row.file_id.clone(),
            source_file_name: row.key.clone(),
            dest_file_name: listing.key.clone(),
            delete_source: false,
            expected_sha1: Some(row.content_sha1.clone()),
            expected_bytes: Some(row.content_length),
        };
        Ok(self.inner.enqueue(spec))
    }

    /// Restore-a-deleted-file (T017 slice 2): the name's newest row must be
    /// its hide marker; unhide = DELETE that marker version (b2's own
    /// semantics — the CLI calls it `file unhide`). Instant, non-
    /// destructive, no copy. The receipt must echo the marker id (loud on
    /// wire drift); success means the name lists again — the UI just
    /// re-walks, there is nothing to map back.
    pub fn unhide_file(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key: String,
    ) -> Result<(), EngineFacadeError> {
        let listing = self.versions_walk(connection_id, &bucket_id, &key)?;
        let marker = versions::unhide_target(&listing).map_err(|e| EngineFacadeError::Plan {
            what: e.sentence(&key),
        })?;
        let (file_id, file_name) = (marker.file_id.clone(), marker.key.clone());
        // The walk proved the session exists; re-borrow for the wire call.
        let session = self
            .connections
            .session(connection_id)
            .expect("walk succeeded, session must still be attached");
        let resp = runtime()
            .block_on(session.delete_file_version(&file_id, &file_name))
            .map_err(|e| EngineFacadeError::Plan {
                what: format!(
                    "unhide '{key}' failed: {}",
                    connection_error_text(&ConnectionError::from(e))
                ),
            })?;
        if resp.file_id != file_id {
            return Err(EngineFacadeError::Plan {
                what: format!(
                    "unhide receipt names {}, sent {file_id} (wire-contract violation)",
                    resp.file_id
                ),
            });
        }
        Ok(())
    }

    /// Permanent delete of ONE key (T017 slice 3): one real engine job
    /// over the FROZEN complete versions walk — truncated walks refuse
    /// loud (a partial plan would be a silent half-delete), hide markers
    /// ride along (leaving one keeps the name hidden), one wire delete
    /// per target. Recovery resumes from the absorb shell; a settled job
    /// is a fully emptied key, cancellations are honest partial states.
    pub fn enqueue_delete_key_permanently(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key: String,
    ) -> Result<JobId, EngineFacadeError> {
        let listing = self.versions_walk(connection_id, &bucket_id, &key)?;
        let rows =
            versions::perm_delete_targets(&listing).map_err(|e| EngineFacadeError::Plan {
                what: e.sentence(&key),
            })?;
        let spec = JobSpec::DeleteVersions {
            connection_id,
            bucket_id,
            key: listing.key.clone(),
            targets: rows
                .iter()
                .map(|r| DeleteTarget {
                    file_id: r.file_id.clone(),
                    file_name: r.key.clone(),
                    bytes: r.content_length,
                })
                .collect::<Vec<_>>()
                .into(),
        };
        Ok(self.inner.enqueue(spec))
    }

    /// Recycle-bin delete (T028 slice 3, architecture B): park the head
    /// content under `trash/<key>` (one-call server-side copy), then
    /// delete the original's WHOLE stack (the frozen enqueue walk — the
    /// same law as [`Self::enqueue_delete_key_permanently`]: truncated
    /// walks refuse loud, hide markers ride along). One engine job: the
    /// copy receipt gates every delete, and a crash mid-stack leaves the
    /// trash copy standing (data-loss direction: toward MORE copies).
    /// One-call ceiling: > 5 GB sources refuse loud until the sliced
    /// composite exists (same wire ceiling the T016 copy verbs honor).
    pub fn enqueue_delete_to_trash(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key: String,
    ) -> Result<JobId, EngineFacadeError> {
        let listing = self.versions_walk(connection_id, &bucket_id, &key)?;
        let rows =
            versions::perm_delete_targets(&listing).map_err(|e| EngineFacadeError::Plan {
                what: e.sentence(&key),
            })?;
        // Head = the newest UPLOAD row (the current visible content). A
        // key whose whole stack is markers has nothing to park — refuse
        // loud, never enqueue a delete-only "trash" job.
        let head =
            rows.iter()
                .find(|r| !r.delete_marker)
                .ok_or_else(|| EngineFacadeError::Plan {
                    what: format!("{key} has no stored version to park in the trash"),
                })?;
        // One-call copy ceiling: b2_copy_file refuses > 5 GB sources on
        // the wire; the sliced trash composite is deliberately not built
        // yet — refuse loud instead of a silent half-feature.
        const ONE_CALL_COPY_CEILING: u64 = 5_000_000_000;
        if head.content_length > ONE_CALL_COPY_CEILING {
            return Err(EngineFacadeError::Plan {
                what: format!(
                    "recycle bin holds files up to 5 GB — {} is {} byte, too big for the trash",
                    key, head.content_length
                ),
            });
        }
        let spec = JobSpec::TrashMove {
            connection_id,
            bucket_id,
            source_file_id: head.file_id.clone(),
            source_file_name: listing.key.clone(),
            dest_file_name: trash::trash_key_for(&listing.key),
            expected_sha1: head.content_sha1.clone().into(),
            expected_bytes: head.content_length.into(),
            targets: rows
                .iter()
                .map(|r| DeleteTarget {
                    file_id: r.file_id.clone(),
                    file_name: r.key.clone(),
                    bytes: r.content_length,
                })
                .collect::<Vec<_>>()
                .into(),
        };
        Ok(self.inner.enqueue(spec))
    }

    /// Recycle-bin restore (T028 slice 3): a PURE server-side copy of the
    /// pinned trash version back to `<key>` (version-accumulation law D5
    /// — the restore adds a version under the original name and the trash
    /// copy is left for its own delete leg or the lifecycle timer). The
    /// head version id comes from the trash listing (a trash key may hold
    /// several copies after retries — restore pins one, by id). Only
    /// trash-prefixed keys restore: the verb must never be handed an
    /// original key and destroy it as a"restore".
    pub fn enqueue_restore_from_trash(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        trash_key: String,
        trash_file_id: String,
    ) -> Result<JobId, EngineFacadeError> {
        let original =
            trash::original_key_of(&trash_key).ok_or_else(|| EngineFacadeError::Plan {
                what: format!(
                    "restore only works inside the trash — {trash_key} is not a trash key"
                ),
            })?;
        if original.is_empty() {
            return Err(EngineFacadeError::Plan {
                what: "cannot restore the trash folder itself".to_string(),
            });
        }
        self.enqueue_copy_file(
            connection_id,
            bucket_id,
            trash_file_id,
            trash_key.clone(),
            original.to_owned(),
        )
    }

    /// Recycle-bin empty (T028 slice 3): perm-delete EVERY trashed key
    /// (one frozen-walk `DeleteVersions` job per trash key — the same
    /// verb [`Self::enqueue_delete_key_permanently`] runs, over the trash
    /// keys; auto-hidden trash copies delete like any marker row). The
    /// listing walk refuses truncated loud: a half-seen trash must never
    /// silently empty. Returns the settled plan — one job per key.
    pub fn enqueue_empty_trash(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
    ) -> Result<Vec<JobId>, EngineFacadeError> {
        let listing = self.trash_walk(connection_id, &bucket_id)?;
        if listing.truncated {
            return Err(EngineFacadeError::Plan {
                what: "trash listing did not fit the walk window — refusing to empty a partially seen trash".to_string(),
            });
        }
        let mut jobs = Vec::with_capacity(listing.items.len());
        for item in &listing.items {
            jobs.push(self.enqueue_delete_key_permanently(
                connection_id,
                bucket_id.clone(),
                trash::trash_key_for(&item.original_key),
            )?);
        }
        Ok(jobs)
    }

    /// The trash prefix walk through the connection (the fetch seam for
    /// [`trash::list_trash`] live — mirrors [`Self::versions_walk`] one
    /// page at a time, same page-size law).
    fn trash_walk(
        &self,
        connection_id: ConnectionId,
        bucket_id: &str,
    ) -> Result<trash::TrashListing, EngineFacadeError> {
        let Some(session) = self.connections.session(connection_id) else {
            return Err(EngineFacadeError::UnknownConnection { connection_id });
        };
        let bucket = bucket_id.to_owned();
        trash::list_trash(|start_name, start_id| {
            let params = ListFilesParams {
                start_file_name: start_name,
                start_file_id: start_id,
                max_file_count: Some(versions::PAGE_SIZE),
                prefix: Some(trash::TRASH_PREFIX.to_owned()),
            };
            let resp = runtime()
                .block_on(session.list_file_versions(&bucket, &params))
                .map_err(ConnectionError::from)
                .map_err(BrowseError::from)?;
            Ok(versions::VersionsPage {
                entries: resp
                    .files
                    .into_iter()
                    .map(|f| versions::VersionEntry {
                        file_id: f.file_id,
                        key: f.file_name,
                        content_length: f.content_length,
                        content_sha1: f.content_sha1,
                        content_type: f.content_type,
                        upload_timestamp: f.upload_timestamp,
                        // `FileInfo.action` is the delete-marker AND the
                        // large-file `start` rows need it verbatim.
                        action: f.action,
                    })
                    .collect(),
                next_file_name: resp.next_file_name,
                next_file_id: resp.next_file_id,
            })
        })
        .map_err(|e| EngineFacadeError::Plan {
            what: format!("trash walk for {bucket_id}: {e}"),
        })
    }

    /// Server-side folder move (T016): one copy (copy+delete) child per
    /// cached row under `key_prefix`, each renamed under the new prefix —
    /// the same mirror_path discipline as directory downloads, but every
    /// rename is server-side. Children route by cached length: a ≤ 5 GB
    /// row rides one `b2_copy_file` call; a larger row slices into a
    /// `b2_copy_part` flow (still a move — the delete leg rides the
    /// finish). Ids come from the freshness-scoped walk (T014); a partially
    /// failed move is structural (T015 law): the batch reports honestly and
    /// `retry_batch_failed` requeues only the failed children.
    pub fn enqueue_move_directory(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
        new_prefix: &str,
        renames: &std::collections::HashMap<String, String>,
    ) -> Result<BatchId, EngineFacadeError> {
        self.enqueue_directory_fanout(
            connection_id,
            bucket_id,
            key_prefix,
            new_prefix,
            renames,
            BatchKind::DirectoryMove,
        )
    }

    /// T016 4b: folder COPY — the same fan-out as [`Self::enqueue_move_directory`]
    /// with `delete_source` never set: every child is a plain server-side
    /// copy (one leg), the source folder is left untouched, and destination
    /// names accumulate versions. `renames` carries per-child leaf override
    /// (collision auto-rename: rel path under `key_prefix` → new leaf name).
    pub fn enqueue_copy_directory(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
        new_prefix: &str,
        renames: &std::collections::HashMap<String, String>,
    ) -> Result<BatchId, EngineFacadeError> {
        self.enqueue_directory_fanout(
            connection_id,
            bucket_id,
            key_prefix,
            new_prefix,
            renames,
            BatchKind::DirectoryCopy,
        )
    }

    /// Shared fan-out body: walk the cache rows under `key_prefix`, plan
    /// CopyMove/CopyLarge children under `new_prefix`, register the batch.
    fn enqueue_directory_fanout(
        &self,
        connection_id: ConnectionId,
        bucket_id: String,
        key_prefix: &str,
        new_prefix: &str,
        renames: &std::collections::HashMap<String, String>,
        kind: BatchKind,
    ) -> Result<BatchId, EngineFacadeError> {
        if self.connections.session(connection_id).is_none() {
            return Err(EngineFacadeError::UnknownConnection { connection_id });
        }
        let rows: Vec<ObjectCacheRow> = shared_db()
            .with(|db| db.list_objects_under_prefix(&bucket_id, key_prefix))
            .map_err(|e| EngineFacadeError::Io {
                what: format!("cache read for folder move: {e}"),
            })?;
        if rows.is_empty() {
            return Err(EngineFacadeError::Plan {
                what: format!(
                    "{}:{} — nothing cached to move (browse the folder first)",
                    bucket_id, key_prefix
                ),
            });
        }
        // ONE auth snapshot for the whole fan-out (T015 directory law):
        // every child plans against the same storage recommendation, and
        // oversized children slice against one consistent part size.
        let session = self
            .connections
            .session(connection_id)
            .expect("walk/rows call already verified the session");
        let storage = runtime().block_on(session.storage_api());
        // Plan-then-fire (T016 slice 3 half-batch law): every child spec is
        // planned against the one auth snapshot before any is enqueued — a
        // plan failure (oversized child, bad naming) must leave NOTHING
        // enqueued, never a batch with fewer children than folders moved.
        let delete_source = kind == BatchKind::DirectoryMove;
        let planned: Vec<JobSpec> = rows
            .iter()
            .map(|row| {
                let rel = row
                    .original_key
                    .strip_prefix(key_prefix)
                    .unwrap_or(&row.original_key);
                let dest_rel = match renames.get(rel) {
                    // Per-child leaf override (collision auto-rename, T016
                    // 4b): the rel's directory part is kept verbatim, only
                    // the leaf swaps — substructure stays mirrored.
                    Some(leaf) => match rel.rfind('/') {
                        Some(slash) => format!("{}/{}", &rel[..slash], leaf),
                        None => leaf.clone(),
                    },
                    None => rel.to_owned(),
                };
                Self::copy_spec_from_row(
                    connection_id,
                    &bucket_id,
                    row.file_id.clone(),
                    format!("{new_prefix}{dest_rel}"),
                    // An oversized child slices server-side (CopyLarge);
                    // it is still a MOVE: the delete leg rides the finish.
                    // A copy child never carries a delete leg at all.
                    delete_source,
                    row,
                    &storage,
                    None,
                )
            })
            .collect::<Result<Vec<_>, EngineFacadeError>>()?;
        let children = planned
            .into_iter()
            .map(|spec| {
                let id = self.inner.enqueue(spec.clone());
                (id, spec)
            })
            .collect();
        self.register_batch(
            kind,
            format!("{}: {} → {}", bucket_id, key_prefix, new_prefix),
            children,
            new_prefix.to_owned(),
            key_prefix.to_owned(),
            Vec::new(),
        )
    }

    fn register_batch(
        &self,
        kind: BatchKind,
        name: String,
        children: Vec<(JobId, JobSpec)>,
        root: String,
        key_prefix: String,
        skipped: Vec<crate::engine::SkippedChild>,
    ) -> Result<BatchId, EngineFacadeError> {
        let id = self.next_batch_id.fetch_add(1, Ordering::SeqCst);
        // T016 slice 3: persist the grouping AND each child's originating
        // spec (the batch's own "initial persist" — per-child enqueues
        // already persisted themselves). A register failure fails loud and
        // cancels every child: a batch that exists in the UI must exist on
        // disk, never a UI-only grouping.
        let mut child_rows = Vec::with_capacity(children.len());
        for (job_id, spec) in &children {
            let json = serde_json::to_string(&PersistedSpec::from(spec)).map_err(|e| {
                EngineFacadeError::Io {
                    what: format!("serialize batch child spec: {e}"),
                }
            })?;
            child_rows.push((*job_id, json));
        }
        let record = crate::db::BatchRecord {
            batch_id: id,
            kind: kind.key().to_owned(),
            name: name.clone(),
            root: root.clone(),
            key_prefix: key_prefix.clone(),
            children: child_rows,
            skipped: skipped
                .iter()
                .map(|c| (c.rel_path.clone(), c.content_length))
                .collect(),
        };
        if let Err(e) = shared_db().with_sql(|db| db.upsert_transfer_batch(&record)) {
            eprintln!(
                "batch registry: persist of batch {id} failed loud — cancelling its children: {e}"
            );
            for (job_id, _) in &children {
                self.inner.cancel(*job_id);
            }
            return Err(EngineFacadeError::Io {
                what: format!("persist the batch registry: {e}"),
            });
        }
        self.batches.lock().expect("engine: batches lock").insert(
            id,
            Batch {
                id,
                kind,
                name,
                children: children.into_iter().map(|(job_id, _)| job_id).collect(),
                root,
                key_prefix,
                skipped,
            },
        );
        Ok(id)
    }

    /// Aggregate snapshot for one batch (derived from live children; a
    /// batch id never registered is `None`).
    pub fn batch_snapshot(&self, id: BatchId) -> Option<BatchSnapshot> {
        let batches = self.batches.lock().expect("engine: batches lock");
        let batch = batches.get(&id)?;
        Some(crate::engine::derive_snapshot(batch, |child| {
            self.inner.snapshot(child)
        }))
    }

    pub fn batch_snapshots(&self) -> Vec<BatchSnapshot> {
        let batches = self.batches.lock().expect("engine: batches lock");
        batches
            .values()
            .map(|batch| crate::engine::derive_snapshot(batch, |child| self.inner.snapshot(child)))
            .collect()
    }

    /// Pause every pausable child. Returns how many accepted (queued
    /// children settle inline; running ones take it at the next checkpoint
    /// boundary — the T010 checkpoint law; already-paused children no-op).
    pub fn pause_batch(&self, id: BatchId) -> usize {
        self.batch_children(id)
            .iter()
            .filter(|&&child| {
                matches!(
                    self.inner.snapshot(child),
                    Some(s) if matches!(s.state, JobState::Queued | JobState::Running | JobState::Pausing)
                ) && self.inner.pause(child)
            })
            .count()
    }

    /// Resume every paused child (back to Queued; the pump re-spawns).
    pub fn resume_batch(&self, id: BatchId) -> usize {
        self.batch_children(id)
            .iter()
            .filter(|&&child| {
                matches!(self.inner.snapshot(child), Some(s) if s.state == JobState::Paused)
                    && self.inner.resume(child)
            })
            .count()
    }

    /// Cancel every active child (queued settle inline; running/paused take
    /// it at the boundary; cancelled ones keep their checkpoint cleanup).
    pub fn cancel_batch(&self, id: BatchId) -> usize {
        self.batch_children(id)
            .iter()
            .filter(|&&child| {
                !matches!(
                    self.inner.snapshot(child),
                    Some(s) if s.state.is_settled() || s.state == JobState::Cancelling
                ) && self.inner.cancel(child)
            })
            .count()
    }

    /// Requeue ONLY the failed children — the batch-retry law: completed
    /// parts are never re-sent; a source that keeps failing keeps failing
    /// loudly (nothing is re-planned behind the user's back).
    pub fn retry_batch_failed(&self, id: BatchId) -> usize {
        self.batch_children(id)
            .iter()
            .filter(|&&child| {
                matches!(self.inner.snapshot(child), Some(s) if s.state == JobState::Failed)
                    && self.inner.requeue(child)
            })
            .count()
    }

    fn batch_children(&self, id: BatchId) -> Vec<JobId> {
        self.batches
            .lock()
            .expect("engine: batches lock")
            .get(&id)
            .map(|b| b.children.clone())
            .unwrap_or_default()
    }

    /// Per-child truth for the batch rows (T016 4c): every child's live
    /// snapshot, in enqueue order. `None` when the id was never registered.
    pub fn batch_child_snapshots(&self, id: BatchId) -> Option<Vec<JobSnapshot>> {
        let batches = self.batches.lock().expect("engine: batches lock");
        let batch = batches.get(&id)?;
        Some(
            batch
                .children
                .iter()
                .filter_map(|child| self.inner.snapshot(*child))
                .collect(),
        )
    }

    // --- control + observation passthroughs (the engine is the truth) ---

    /// The pure planner — split out for unit-testing the slice math offline.
    /// Thin wrapper over `b2_client::plan_large_parts`; kept here so the
    /// bridge never imports b2-client (D1).
    fn plan_for(
        size: u64,
        recommended: u64,
        minimum: u32,
    ) -> Result<Vec<PartSlice>, EngineFacadeError> {
        let plans =
            b2_client::large_files::plan_large_parts(size, minimum, recommended).map_err(|e| {
                EngineFacadeError::Plan {
                    what: e.to_string(),
                }
            })?;
        Ok(plans
            .into_iter()
            .map(|p| PartSlice {
                number: p.part_number,
                offset: p.offset,
                len: p.len,
            })
            .collect())
    }

    // --- control + observation passthroughs (the engine is the truth) ---

    pub fn pause(&self, job_id: JobId) -> bool {
        self.inner.pause(job_id)
    }

    pub fn resume(&self, job_id: JobId) -> bool {
        self.inner.resume(job_id)
    }

    pub fn cancel(&self, job_id: JobId) -> bool {
        self.inner.cancel(job_id)
    }

    pub fn requeue(&self, job_id: JobId) -> bool {
        self.inner.requeue(job_id)
    }

    pub fn snapshot(&self, job_id: JobId) -> Option<JobSnapshot> {
        self.inner.snapshot(job_id)
    }

    pub fn snapshots(&self) -> Vec<JobSnapshot> {
        self.inner.snapshots()
    }

    /// Snapshot-on-attach + live tail in one call (engine law 2).
    pub fn subscribe(
        &self,
    ) -> (
        Vec<JobSnapshot>,
        tokio::sync::broadcast::Receiver<Arc<TransferEvent>>,
    ) {
        self.inner.subscribe()
    }
}

/// Subscriber contract: return true to keep receiving, false to detach (the
/// forwarding task ends; the engine is untouched). Receives every event the
/// bus publishes; broadcast-lag gaps are skipped and healed by snapshot
/// re-fetches on the client side.
pub type EventCallback = Box<dyn FnMut(&TransferEvent) -> bool + Send + 'static>;

/// Run an event-forwarding loop on the process-global runtime (law 3).
///
/// Spawned, not awaited: the caller's thread returns immediately. The loop
/// owns the receiver; when the callback detaches or the bus closes the task
/// ends. Lagged subscribers skip missed events (snapshot re-fetch heals).
pub fn watch_events(engine: &Arc<TransferEngine>, on_event: EventCallback) {
    let (_snapshots, mut rx) = engine.subscribe();
    runtime().spawn(async move {
        let mut on_event = on_event;
        loop {
            match rx.recv().await {
                Ok(event) => {
                    if !on_event(event.as_ref()) {
                        break; // subscriber detached — exit quietly
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    // Skipped events heal via snapshot re-fetch; keep going.
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

/// The ONE process engine (law 1) — defaults: sane budgets (8 global / 4 per
/// connection), default retry taxonomy, roomy event bus.
static ENGINE: OnceLock<Arc<TransferEngine>> = OnceLock::new();

pub fn engine() -> &'static Arc<TransferEngine> {
    ENGINE.get_or_init(|| {
        // T011 law: the ONE real engine boots WITH durability + recovery —
        // unfinished ledger rows (killed-mid-transfer work) reappear as
        // Paused jobs on the very first attach, resumable from the UI.
        TransferEngine::spawn_with_sinks(
            RetryPolicy::default(),
            BudgetConfig::default(),
            1024,
            std::sync::Arc::new(crate::engine::DbHistory),
            std::sync::Arc::new(crate::engine::DbCheckpoints),
            true,
        )
    })
}

// --- tests (offline: no wire call ever fires — see each test's proof) ---
// Scope law: engine STATE laws (pause/cancel/settle ordering) are T010's
// 43-tests' domain. These tests assert facade-owned logic only: planning
// math, loud enqueue errors, spec-derived snapshot fields (kind/bytes are
// stable across any pump race), and event-stream delivery. The fake session
// points at a `.test` domain — any racy op fails fast at DNS, offline.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::auth_shell;

    /// Fake session with a TINY recommended part size so multipart paths
    /// exercise offline (sizes come from the auth snapshot — no network).
    /// The minimum drops with it: `plan_large_parts` enforces
    /// recommended >= minimum, and the planner must accept the tiny size.
    fn fake_session(recommended: u64) -> Arc<B2Session> {
        let mut auth = auth_shell();
        auth.api_info.storage_api.recommended_part_size = recommended;
        auth.api_info.storage_api.absolute_minimum_part_size =
            recommended.min(u32::MAX as u64) as u32;
        Arc::new(B2Session::from_auth("test-key", "test-app-key", auth))
    }

    fn small_engine() -> Arc<TransferEngine> {
        TransferEngine::spawn(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
            BudgetConfig::default(),
            64,
        )
    }

    fn tmp_file(tag: &str, size: usize) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("t012-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("tmp dir");
        let path = dir.join(tag);
        std::fs::write(&path, vec![0xAB; size]).expect("tmp file");
        path
    }

    /// Tier-B leg finding (2026-12-08): the root-less directory keys. A
    /// directory upload MUST land under the caller's key prefix — the
    /// engine used to drop it on the wire (children landed at the bucket
    /// root while the batch NAME advertised the prefix). The join law is
    /// the fan-out's: `{key_prefix}{rel}`, prefix carries its trailing
    /// slash, "" = bucket root.
    #[test]
    fn upload_directory_children_carry_the_key_prefix() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        let dir = std::env::temp_dir().join(format!("t015-diru-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).expect("tree dir");
        std::fs::write(dir.join("top.bin"), vec![0xAB; 10]).expect("root file");
        std::fs::write(dir.join("sub/leaf.bin"), vec![0xCD; 12]).expect("nested file");

        let batch = engine
            .enqueue_upload_directory(conn, "4_zbucket".into(), &dir, "p/live/")
            .expect("directory batch enqueued");
        let names: Vec<String> = engine
            .batch_child_snapshots(batch)
            .expect("children")
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert!(
            names.iter().any(|n| n == "p/live/top.bin"),
            "root child carries the prefix: {names:?}"
        );
        assert!(
            names.iter().any(|n| n == "p/live/sub/leaf.bin"),
            "nested child prefixes then mirrors the rel path: {names:?}"
        );
        std::fs::remove_dir_all(&dir).ok();

        // "" stays the bucket root (the copy/move fan-out's empty-prefix
        // law) — a root-level dump is only ever EXPLICIT.
        let dir2 = std::env::temp_dir().join(format!("t015-diru2-{}", std::process::id()));
        std::fs::create_dir_all(&dir2).expect("tree dir 2");
        std::fs::write(dir2.join("only.bin"), vec![0xEF; 8]).expect("file");
        let batch2 = engine
            .enqueue_upload_directory(conn, "4_zbucket".into(), &dir2, "")
            .expect("rootless batch enqueued");
        let names2: Vec<String> = engine
            .batch_child_snapshots(batch2)
            .expect("children 2")
            .into_iter()
            .map(|s| s.name)
            .collect();
        assert_eq!(names2, vec!["only.bin".to_owned()], "empty prefix = root");
        std::fs::remove_dir_all(&dir2).ok();
    }

    #[test]
    fn small_upload_accepted_with_spec_derived_totals() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        let path = tmp_file("small", 50);
        let job = engine
            .enqueue_upload_file(
                conn,
                "4_zbucket".into(),
                "s.bin".into(),
                "application/octet-stream".into(),
                &path,
                None,
            )
            .expect("enqueue");
        let snap = engine
            .snapshot(job)
            .expect("job must exist right after enqueue");
        assert_eq!(snap.kind, crate::engine::JobKind::Upload);
        assert_eq!(snap.bytes_total, 50);
        assert_eq!(snap.connection_id, conn);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn large_upload_accepted_when_above_recommended_size() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100)); // recommended 100 B!
        // 250 B file > recommended → the LARGE path; planning math is proven
        // separately (slice_plan_math_is_exact). Here: no Err, job accepted.
        let path = tmp_file("large", 250);
        let job = engine
            .enqueue_upload_file(
                conn,
                "4_zbucket".into(),
                "l.bin".into(),
                "application/octet-stream".into(),
                &path,
                None,
            )
            .expect("enqueue");
        let snap = engine.snapshot(job).expect("job must exist");
        assert_eq!(snap.kind, crate::engine::JobKind::Upload);
        assert_eq!(snap.bytes_total, 250);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn slice_plan_math_is_exact() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Pure planning: boundary + rounding. (Planner law recommended >=
        // minimum is asserted below with an absurd pair.)
        let plan = TransferEngine::plan_for(250, 100, 1).expect("plan");
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].number, 1);
        assert_eq!((plan[0].offset, plan[0].len), (0, 100));
        assert_eq!((plan[1].offset, plan[1].len), (100, 100));
        assert_eq!((plan[2].offset, plan[2].len), (200, 50));
        // Exactly-recommended stays a single payload (small path), not a plan:
        // the planner itself calls that out (facade never reaches it — size
        // check happens first — but the planner contract stays loud).
        assert!(
            TransferEngine::plan_for(100, 100, 1)
                .unwrap_err()
                .to_string()
                .contains("fits one part")
        );
        // Absurd auth (recommended < minimum) fails loud instead of looping.
        let err = TransferEngine::plan_for(10_000, 4, 5_000_000).unwrap_err();
        assert!(err.to_string().contains("minimum"));
    }

    #[test]
    fn unknown_connection_fails_before_enqueue() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Boot repair replays persisted batches whose children never
        // became durable (T016 slice 3): a prior test's batch row can
        // re-enqueue as live jobs at THIS boot. This test asserts a
        // virgin engine — start from empty transfer tables (flake
        // 2026-12-09, sibling of the all-skipped fix).
        crate::test_support::wipe_engine_transfer_tables();
        let engine = small_engine();
        let path = tmp_file("orphan", 10);
        let err = engine
            .enqueue_upload_file(
                99,
                "4_zbucket".into(),
                "x.bin".into(),
                "application/octet-stream".into(),
                &path,
                None,
            )
            .expect_err("unknown connection is loud");
        assert!(matches!(
            err,
            EngineFacadeError::UnknownConnection { connection_id: 99 }
        ));
        assert!(engine.snapshots().is_empty());
        let dl = engine
            .enqueue_download(
                99,
                "4_zbucket".into(),
                "4_zfile".into(),
                "x".into(),
                "sha".into(),
                None,
            )
            .expect_err("download path checks too");
        assert!(matches!(
            dl,
            EngineFacadeError::UnknownConnection { connection_id: 99 }
        ));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn missing_source_fails_at_enqueue_not_in_the_engine() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Boot repair replays persisted batches whose children never
        // became durable (T016 slice 3): a prior test's batch row can
        // re-enqueue as live jobs at THIS boot. This test asserts a
        // virgin engine, so start from empty transfer tables (flake
        // 2026-12-09, sibling of the all-skipped fix).
        crate::test_support::wipe_engine_transfer_tables();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        let err = engine
            .enqueue_upload_file(
                conn,
                "4_zbucket".into(),
                "ghost.bin".into(),
                "application/octet-stream".into(),
                "/nonexistent/t012/ghost",
                None,
            )
            .expect_err("missing source is loud at enqueue");
        assert!(matches!(err, EngineFacadeError::Io { .. }));
        assert!(engine.snapshots().is_empty());
    }

    #[test]
    fn download_enqueues_with_destination() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        let job = engine
            .enqueue_download(
                conn,
                "4_zbucket-dl".into(),
                "4_zfile123".into(),
                "out.bin".into(),
                "abc".into(),
                Some(std::env::temp_dir().join("t012-dl-out")),
            )
            .expect("enqueue download");
        let snap = engine.snapshot(job).expect("job must exist");
        assert_eq!(snap.kind, crate::engine::JobKind::Download);
        std::fs::remove_file(std::env::temp_dir().join("t012-dl-out")).ok();
    }

    #[test]
    fn watcher_delivery_and_detach_are_exact() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        let (tx, rx) = mpsc::channel::<TransferEvent>();
        // The callback detaches on the FIRST event: exactly one event crosses
        // (loop shape: recv → callback → false → break, BEFORE the next recv).
        watch_events(
            &engine,
            Box::new(move |ev| {
                let _ = tx.send(ev.clone());
                false // detach immediately after the first delivery
            }),
        );

        let path = tmp_file("watched1", 10);
        let _ = engine
            .enqueue_upload_file(
                conn,
                "4_zbucket".into(),
                "w1.bin".into(),
                "application/octet-stream".into(),
                &path,
                None,
            )
            .expect("enqueue");
        let first = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("Queued must reach the subscriber");
        assert!(matches!(first, TransferEvent::Queued { .. }));

        // A second job publishes its own Queued AFTER the detach — it must
        // never reach this (dead) subscriber.
        let path2 = tmp_file("watched2", 10);
        let _ = engine
            .enqueue_upload_file(
                conn,
                "4_zbucket".into(),
                "w2.bin".into(),
                "application/octet-stream".into(),
                &path2,
                None,
            )
            .expect("enqueue");
        assert!(
            rx.recv_timeout(std::time::Duration::from_millis(300))
                .is_err(),
            "a detached subscriber must receive nothing more"
        );
        std::fs::remove_file(&path).ok();
        std::fs::remove_file(&path2).ok();
    }

    #[test]
    fn singleton_is_process_wide() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        assert!(std::ptr::eq(engine(), engine()));
    }

    #[test]
    fn mirror_path_maps_components_and_never_collides() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let mut taken = std::collections::HashSet::new();
        let dir = std::env::temp_dir();
        // Legal leaf maps through verbatim (display_name_of is NFC + safe).
        let a = mirror_path(&dir, "photos/2024/trip.txt", &mut taken);
        assert_eq!(a.file_name().unwrap().to_string_lossy(), "trip.txt");
        assert!(a.parent().unwrap().ends_with("2024"));
        // Windows-illegal segment chars are mapped per component (T006).
        let b = mirror_path(&dir, "a<b/c>d?.txt", &mut taken);
        assert!(
            !b.file_name().unwrap().to_string_lossy().contains('<')
                && !b.file_name().unwrap().to_string_lossy().contains('>')
                && !b.file_name().unwrap().to_string_lossy().contains('?')
        );
        // Two keys that sanitize identically get distinct destinations
        // (-1 suffix before the extension), so no child overwrites another:
        // `a<b.txt` maps to `a_b.txt`, so a literal `a_b.txt` collides.
        take_reset(&mut taken);
        let c1 = mirror_path(&dir, "x/a<b.txt", &mut taken);
        let c2 = mirror_path(&dir, "x/a_b.txt", &mut taken);
        assert_eq!(c1.file_name().unwrap().to_string_lossy(), "a_b.txt");
        assert_ne!(c1, c2, "colliding sanitized names must be disambiguated");
        assert!(c2.file_name().unwrap().to_string_lossy().contains("-1"));
    }

    fn take_reset(taken: &mut std::collections::HashSet<String>) {
        taken.clear();
    }

    // ---- T016 cache-drop law, option A: enqueue gate = freshness ----

    /// Seed a bucket + one cached row. `upsert_object` stamps
    /// `bucket_cache.last_listed` NOW, so post-seed the bucket is fresh (the
    /// accept case); the refuse cases backdate or never walked.
    fn seed_cached_row(bucket: &str, key: &str) {
        crate::test_support::test_data_dir();
        shared_db()
            .with_sql(|db| {
                db.upsert_bucket(&crate::db::BucketCacheRow {
                    bucket_id: bucket.to_owned(),
                    bucket_name: format!("{bucket}-name"),
                    bucket_type: "allPrivate".to_owned(),
                    revision: 1,
                })?;
                db.upsert_object(
                    bucket,
                    &crate::db::ObjectCacheRow {
                        original_key: key.to_owned(),
                        file_id: format!("4_{bucket}_row"),
                        content_length: 150,
                        content_sha1: "deadbeef".to_owned(),
                        content_type: "application/octet-stream".to_owned(),
                        upload_timestamp: 0,
                    },
                )?;
                Ok(())
            })
            .expect("seed cached row");
    }

    #[test]
    fn copy_verb_refuses_when_listing_stale_or_never_walked() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));

        // Stale: a row exists, but the walk that earned it is ancient — the
        // delete leg of some completed move may have removed this version
        // long ago. Row existence must NOT be the gate; freshness is.
        seed_cached_row("4_zz_t016_gate_stale", "docs/gone.txt");
        shared_db()
            .with_sql(|db| {
                db.backdate_last_listed("4_zz_t016_gate_stale", "2020-01-01T00:00:00.000Z")
            })
            .expect("backdate");
        let refusal = engine
            .enqueue_copy_file(
                conn,
                "4_zz_t016_gate_stale".into(),
                "4_zz_t016_gate_stale_row".into(),
                "docs/gone.txt".into(),
                "docs/new.txt".into(),
            )
            .expect_err("stale listing must refuse copy");
        assert!(
            refusal.to_string().contains("stale"),
            "refusal must steer to a re-list: {refusal}"
        );

        // Never walked: no bucket row at all -> no stamp -> not fresh, same
        // refusal even though the cache is trivially empty too.
        let refusal = engine
            .enqueue_copy_file(
                conn,
                "4_zz_t016_gate_neverwalked".into(),
                "4_ghost".into(),
                "docs/other.txt".into(),
                "docs/dst.txt".into(),
            )
            .expect_err("never-walked listing must refuse copy");
        assert!(
            refusal.to_string().contains("stale"),
            "refusal must steer to a re-list: {refusal}"
        );
    }

    #[test]
    fn copy_verb_accepts_fresh_listing_rows() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        seed_cached_row("4_zz_t016_gate_fresh", "docs/a.txt");
        let job = engine
            .enqueue_copy_file(
                conn,
                "4_zz_t016_gate_fresh".into(),
                "4_zz_t016_gate_fresh_row".into(),
                "docs/a.txt".into(),
                "docs/b.txt".into(),
            )
            .expect("fresh listing must accept copy");
        let snap = engine.snapshot(job).expect("job exists after enqueue");
        assert_eq!(snap.kind, crate::engine::JobKind::Copy);
    }

    // --- T016 slice 2 routing pins: the ceiling math that picks ONE-CALL
    // CopyMove vs SLICED CopyLarge, offline (copy_spec_from_row never wires).

    fn routing_row(len: u64) -> crate::db::ObjectCacheRow {
        crate::db::ObjectCacheRow {
            original_key: "orig/huge.bin".into(),
            file_id: "4_origrow".into(),
            content_length: len,
            content_sha1: "sha1_routing".into(),
            content_type: "application/pdf".into(),
            upload_timestamp: 1,
        }
    }

    fn routing_storage(recommended: u64) -> b2_client::types::auth::StorageApi {
        let mut auth = auth_shell();
        auth.api_info.storage_api.recommended_part_size = recommended;
        auth.api_info.storage_api.absolute_minimum_part_size =
            recommended.min(u32::MAX as u64) as u32;
        auth.api_info.storage_api
    }

    #[test]
    fn copy_routing_keeps_one_call_at_and_below_the_ceiling() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // 300 B → one-call copy with exact expectations.
        let spec = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            true,
            &routing_row(300),
            &routing_storage(100),
            None,
        )
        .expect("a tiny source routes");
        assert!(matches!(
            spec,
            crate::engine::JobSpec::CopyMove {
                expected_sha1: Some(sha),
                expected_bytes: Some(300),
                delete_source: true,
                ..
            } if sha == "sha1_routing"
        ));

        // EXACTLY at the 5 GB DECIMAL ceiling the one-call path still rides
        // (the ceiling is inclusive — 4 GB+1 would not be, but 5 GB exactly is).
        let at = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            false,
            &routing_row(crate::versions::MAX_COPY_FILE_BYTES),
            &routing_storage(100),
            None,
        )
        .expect("the ceiling source routes");
        assert!(
            matches!(at, crate::engine::JobSpec::CopyMove { .. }),
            "exactly-at-ceiling rides the one-call path"
        );
    }

    #[test]
    fn copy_routing_slices_one_byte_past_the_ceiling() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let over = crate::versions::MAX_COPY_FILE_BYTES + 1;
        let spec = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            true,
            &routing_row(over),
            &routing_storage(100_000_000), // 100 MB recommended
            None,
        )
        .expect("an over-ceiling source routes sliced");
        match spec {
            crate::engine::JobSpec::CopyLarge {
                plan,
                delete_source,
                expected_bytes,
                source_file_name,
                dest_file_name,
                ..
            } => {
                assert!(delete_source, "the move flag rides the sliced kind");
                assert_eq!(expected_bytes, over);
                assert_eq!(
                    source_file_name, "orig/huge.bin",
                    "no override → the row's own ORIGINAL key names the source"
                );
                assert_eq!(dest_file_name, "dst-name.txt");
                // Every slice ≤ the 5 GB copy ceiling, total == the source len,
                // and the recommended size drives the slice count.
                let total: u64 = plan.iter().map(|s| s.len).sum();
                assert_eq!(total, over, "slices tile the source exactly");
                assert!(
                    plan.iter()
                        .all(|s| s.len <= crate::versions::MAX_COPY_FILE_BYTES),
                    "no slice exceeds the copy ceiling"
                );
                assert_eq!(plan.len(), 51, "⌈5 GB+1 / 100 MB⌉ = 51 slices");
                assert_eq!(plan[0].number, 1);
                assert_eq!(plan[50].offset, over - 1);
                assert_eq!(plan[50].len, 1, "the last slice carries the straggler byte");
            }
            other => panic!("expected a sliced CopyLarge spec, got {other:?}"),
        }
    }

    #[test]
    fn copy_routing_clamps_an_oversized_recommended_size() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // rec 8 GB > the 5 GB copy ceiling: the CLAMP makes every slice ≤
        // ceiling (a single 6 GB slice would breach b2_copy_part's ceiling —
        // the doc-verified part-number cap is 10000, NOT part bytes).
        let spec = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            false,
            &routing_row(6_000_000_000),
            &routing_storage(8_000_000_000),
            None,
        )
        .expect("a clamped recommended still plans");
        match spec {
            crate::engine::JobSpec::CopyLarge { plan, .. } => {
                assert_eq!(plan.len(), 2, "6 GB @ 5 GB slices = 2");
                assert_eq!(plan[0].len, crate::versions::MAX_COPY_FILE_BYTES);
                assert_eq!(plan[1].len, 1_000_000_000);
            }
            other => panic!("expected a sliced CopyLarge spec, got {other:?}"),
        }
    }

    #[test]
    fn copy_routing_refuses_a_sub_minimum_recommended_size() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // rec 4 B < min 5 B: planning is IMPOSSIBLE no matter the ceiling —
        // enqueue refuses loud (Plan error) instead of inventing a slice size.
        let err = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            false,
            &routing_row(crate::versions::MAX_COPY_FILE_BYTES + 1),
            &routing_storage(4),
            None,
        );
        assert!(
            matches!(err, Err(EngineFacadeError::Plan { .. })),
            "a sub-minimum recommended size refuses loud: {err:?}"
        );
    }

    #[test]
    fn move_routing_flags_ride_both_kinds() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // A small row with move=true stays CopyMove-kind MOVE (delete rides).
        let small_move = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            true,
            &routing_row(9),
            &routing_storage(100),
            None,
        )
        .expect("a tiny move routes");
        assert!(matches!(
            small_move,
            crate::engine::JobSpec::CopyMove { .. }
        ));
        assert_eq!(
            crate::engine::JobSpec::kind(&small_move),
            crate::engine::JobKind::Move
        );
        // An over-ceiling row with move=true routes CopyLarge-kind MOVE.
        let large_move = TransferEngine::copy_spec_from_row(
            7,
            "4_zbucket",
            "src-name.txt".to_string(),
            "dst-name.txt".to_string(),
            true,
            &routing_row(crate::versions::MAX_COPY_FILE_BYTES + 1),
            &routing_storage(100_000_000),
            None,
        )
        .expect("a big move routes sliced");
        assert_eq!(
            crate::engine::JobSpec::kind(&large_move),
            crate::engine::JobKind::Move
        );
    }

    // ---- T016 slice 2: directory-move fan-out over mixed child sizes. The
    // ONE auth snapshot feeds every child's copy_spec_from_row; an oversized
    // child routes via the CopyLarge branch (and fails loud when its plan is
    // impossible) while small children keep the one-call branch.

    fn seed_row_with_len(bucket: &str, key: &str, len: u64) {
        crate::test_support::test_data_dir();
        shared_db()
            .with_sql(|db| {
                db.upsert_bucket(&crate::db::BucketCacheRow {
                    bucket_id: bucket.to_owned(),
                    bucket_name: format!("{bucket}-name"),
                    bucket_type: "allPrivate".to_owned(),
                    revision: 1,
                })?;
                db.upsert_object(
                    bucket,
                    &crate::db::ObjectCacheRow {
                        original_key: key.to_owned(),
                        file_id: format!("4_{bucket}_row"),
                        content_length: len,
                        content_sha1: "deadbeef".to_owned(),
                        content_type: "application/octet-stream".to_owned(),
                        upload_timestamp: 0,
                    },
                )?;
                Ok(())
            })
            .expect("seed cached row with length");
    }

    fn session_with_part_sizes(recommended: u64, minimum: u32) -> Arc<B2Session> {
        let mut auth = auth_shell();
        auth.api_info.storage_api.recommended_part_size = recommended;
        auth.api_info.storage_api.absolute_minimum_part_size = minimum;
        Arc::new(B2Session::from_auth("test-key", "test-app-key", auth))
    }

    #[test]
    fn directory_move_fans_out_small_children_one_call_and_oversized_sliced() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let small_engine = Arc::new(TransferEngine::spawn(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
            BudgetConfig::default(),
            64,
        ));
        let oversized = crate::versions::MAX_COPY_FILE_BYTES + 7;
        seed_row_with_len("4_zz_t016s2_dir_small", "docs/a.txt", 150);
        seed_row_with_len("4_zz_t016s2_dir_big", "docs/huge.bin", oversized);
        let conn = small_engine.attach_session(session_with_part_sizes(100_000_000, 5_000_000));
        let children = small_engine
            .enqueue_move_directory(
                conn,
                "4_zz_t016s2_dir_small".into(),
                "docs/",
                "docs2/",
                &HashMap::new(),
            )
            .and_then(|small_batch| {
                small_engine
                    .enqueue_move_directory(
                        conn,
                        "4_zz_t016s2_dir_big".into(),
                        "docs/",
                        "docs2/",
                        &HashMap::new(),
                    )
                    .map(|big_batch| (small_batch, big_batch))
            })
            .expect("both folder moves enqueue");
        let (small_batch, big_batch) = children;
        let small_snapshots = small_engine
            .batch_children(small_batch)
            .into_iter()
            .map(|id| small_engine.snapshot(id).expect("child snapshot"))
            .collect::<Vec<_>>();
        assert_eq!(small_snapshots.len(), 1);
        assert_eq!(small_snapshots[0].kind, crate::engine::JobKind::Move);
        assert_eq!(small_snapshots[0].bytes_total, 150, "one-call child");

        let big_snapshots = small_engine
            .batch_children(big_batch)
            .into_iter()
            .map(|id| small_engine.snapshot(id).expect("child snapshot"))
            .collect::<Vec<_>>();
        assert_eq!(big_snapshots.len(), 1);
        assert_eq!(
            big_snapshots[0].kind,
            crate::engine::JobKind::Move,
            "an oversized child is STILL a move: the delete rides the finish"
        );
        assert_eq!(
            big_snapshots[0].bytes_total, oversized,
            "the sliced child carries the exact source size"
        );
    }

    #[test]
    fn directory_move_fails_loud_when_an_oversized_child_cannot_plan() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = Arc::new(TransferEngine::spawn(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
            BudgetConfig::default(),
            64,
        ));
        // rec 4 B < min 5 B: the SMALL child routes one-call (no planner), but
        // the oversized child hits the CopyLarge branch — whose planner refuses
        // loud. The WHOLE fan-out fails (collect law: no half-batch landings).
        seed_row_with_len("4_zz_t016s2_dir_noplan_small", "docs/a.txt", 150);
        seed_row_with_len(
            "4_zz_t016s2_dir_noplan_big",
            "docs/huge.bin",
            crate::versions::MAX_COPY_FILE_BYTES + 1,
        );
        let conn = engine.attach_session(session_with_part_sizes(4, 5));
        let err = engine
            .enqueue_move_directory(
                conn,
                "4_zz_t016s2_dir_noplan_big".into(),
                "docs/",
                "docs2/",
                &HashMap::new(),
            )
            .expect_err("the oversized child's plan must refuse");
        assert!(matches!(err, EngineFacadeError::Plan { .. }), "{err:?}");
    }
    // ---- T016 slice 3: the persisted batch registry ----

    /// A CopyMove spec (the folder-move children) built inline — the
    /// connection id is irrelevant for registry rows (no wire fires).
    fn move_spec_child(connection: u64, name: &str) -> JobSpec {
        crate::engine::JobSpec::CopyMove {
            connection_id: connection,
            bucket_id: "bkt-seed".into(),
            source_file_id: format!("4_{name}"),
            source_file_name: format!("{name}.txt"),
            dest_file_name: format!("{name}-dest.txt"),
            delete_source: true,
            expected_sha1: None,
            expected_bytes: None,
        }
    }

    fn registry_engine(recover: bool) -> Arc<TransferEngine> {
        crate::test_support::test_data_dir();
        // The db-backed checkpoint sink matters: a recover=true boot scans
        // THE SINK for shells — a MemoryCheckpoints boot would see nothing
        // (that gap is exactly why the repair re-enqueues from the
        // registry), while the production singleton boots over DbCheckpoints.
        TransferEngine::spawn_with_sinks(
            RetryPolicy::default(),
            BudgetConfig::default(),
            64,
            std::sync::Arc::new(crate::engine::DbHistory),
            std::sync::Arc::new(crate::engine::DbCheckpoints),
            recover,
        )
    }

    fn list_batches() -> Vec<crate::db::BatchRecord> {
        shared_db()
            .with_sql(|db| db.list_transfer_batches())
            .expect("list transfer batches")
    }

    #[test]
    fn register_batch_persists_grouping_and_child_specs() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = registry_engine(false);
        let s1 = move_spec_child(1, "reg-a");
        let s2 = move_spec_child(1, "reg-b");
        let c1 = engine.inner.enqueue(s1.clone());
        let c2 = engine.inner.enqueue(s2.clone());
        let id = engine
            .register_batch(
                crate::engine::BatchKind::DirectoryMove,
                "docs move".into(),
                vec![(c1, s1.clone()), (c2, s2.clone())],
                "docs".into(),
                "docs/".into(),
                Vec::new(),
            )
            .expect("register must persist");
        let rows = list_batches();
        let row = rows
            .iter()
            .find(|r| r.batch_id == id)
            .expect("the registered batch must land in the db");
        assert_eq!(
            row.kind, "directory_move",
            "persisted kind is the stable token"
        );
        assert_eq!(row.name, "docs move");
        assert_eq!(row.root, "docs");
        assert_eq!(row.key_prefix, "docs/");
        assert_eq!(row.children.len(), 2, "both children persisted");
        for ((job_id, json), spec) in row.children.iter().zip(&[&s1, &s2]) {
            assert_eq!(*job_id, if job_id == &c1 { c1 } else { c2 });
            let persisted: crate::engine::PersistedSpec =
                serde_json::from_str(json).expect("child json");
            assert_eq!(
                persisted,
                crate::engine::PersistedSpec::from(*spec),
                "the row's spec round-trips exactly"
            );
        }
        // The in-memory registry holds the LIVE ids (not the persisted copy).
        let snap = engine.batch_snapshot(id).expect("batch registered");
        assert_eq!(snap.children_total, 2);
    }

    #[test]
    fn boot_repairs_the_registry_and_lifts_the_fresh_id_ceiling() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Seed the world the KILL leaves behind, then boot a recovering
        // engine over it: child 50041 settled (history row), child 50042's
        // ledger shell is live (recovery rehydrates it Paused), child 50043
        // was killed queued-but-unclaimed (no ledger row — a gap), and
        // child 50999's persisted spec is garbage (corrupt row).
        let engine0 = registry_engine(false); // boots the (empty) registry
        let specs = [
            move_spec_child(1, "repair-a"),
            move_spec_child(1, "repair-b"),
            move_spec_child(1, "repair-c"),
        ];
        let j41 =
            serde_json::to_string(&crate::engine::PersistedSpec::from(&specs[0])).expect("json 41");
        let j42 =
            serde_json::to_string(&crate::engine::PersistedSpec::from(&specs[1])).expect("json 42");
        let j43 =
            serde_json::to_string(&crate::engine::PersistedSpec::from(&specs[2])).expect("json 43");
        shared_db()
            .with_sql(|db| {
                // 50041 settled: history row only.
                db.record_history(&crate::db::HistoryRecord {
                    job_id: 50041,
                    kind: "copy_move".into(),
                    bucket_id: "bkt-seed".into(),
                    remote_key: "repair-a-dest.txt".into(),
                    local_path: "repair-a-dest.txt".into(),
                    total_bytes: 8,
                    outcome: "completed".into(),
                    error: None,
                })?;
                // 50042 live-but-paused: durable ledger shell + payload.
                let spec42 = &specs[1];
                let ledger = crate::engine::ledger_row_of(50042, spec42, None);
                db.record_job_with_checkpoint(
                    &ledger,
                    &crate::engine::payload_of(spec42, None, None, None)
                        .to_json()
                        .expect("payload json 42"),
                )?;
                // The batch registry row itself: the grouping the facade
                // persisted before the kill.
                db.upsert_transfer_batch(&crate::db::BatchRecord {
                    batch_id: 9201,
                    kind: "directory_move".into(),
                    name: "killed move".into(),
                    root: "docs".into(),
                    key_prefix: "docs/".into(),
                    children: vec![
                        (50041, j41.clone()),
                        (50042, j42.clone()),
                        (50043, j43.clone()),
                        (50999, "{not json".into()),
                    ],
                    skipped: Vec::new(),
                })?;
                Ok(())
            })
            .expect("seed kill-window world");
        drop(engine0);

        // Boot a RECOVERING engine: the ledger rehydrates 50042 (Paused)
        // BEFORE the registry repair walks its children.
        let engine = registry_engine(true);
        let live42 = engine
            .snapshot(50042)
            .expect("the ledger shell rehydrates as a live job");
        assert_eq!(live42.state, crate::engine::JobState::Paused);

        // Leg W view law (2026-12-08): the settled child 50041 must appear
        // in the per-child VIEW too. A fresh process rehydrates ledger
        // shells only, so with no adoption the view silently shrank to 1
        // while the registry held 4 — exactly the live leg's failure.
        let done41 = engine
            .snapshot(50041)
            .expect("the settled child is ADOPTED from the history row");
        assert_eq!(done41.state, crate::engine::JobState::Done);
        assert_eq!(done41.kind, crate::engine::JobKind::Move);
        assert_eq!(done41.bytes_total, 8);
        assert!(done41.bytes_done == 8, "adopted done child is fully done");

        let batches_db = list_batches();
        let row = batches_db
            .iter()
            .find(|r| r.batch_id == 9201)
            .expect("the seeded batch row is repaired in place");
        let ids: Vec<u64> = row.children.iter().map(|(id, _)| *id).collect();
        assert_eq!(
            ids.len(),
            3,
            "the settled, the live, and ONE fresh re-enqueue; the corrupt spec dropped loud"
        );
        assert_eq!(ids[0], 50041, "the settled child is kept verbatim");
        assert_eq!(ids[1], 50042, "the live recovered shell is kept verbatim");
        let fresh = ids[2];
        // The ceiling law: the fresh id mints ABOVE the history high-water
        // (50041 < 50042 < ... but history's max is 50041) AND above every
        // live id (50042 from the rehydrated ledger).
        let max_history = shared_db()
            .with(|db| db.max_history_job_id())
            .expect("history ceiling")
            .expect("a settled row exists");
        // Live ceiling EXCLUDING the repair's own fresh children (their rows
        // only exist because the repair minted them above the PRE-repair
        // world's ceilings — comparing against themselves would be nonsense).
        let max_live = shared_db()
            .with_sql(|db| db.load_unfinished_jobs())
            .expect("ledger scan")
            .iter()
            .map(|(r, _)| r.job_id)
            .filter(|id| !ids[2..].contains(id))
            .max()
            .unwrap_or(0);
        assert!(
            fresh > max_history && fresh > max_live,
            "fresh id {fresh} must clear BOTH ceilings (history {max_history}, live {max_live})"
        );
        assert!(
            engine.snapshot(fresh).is_some(),
            "the re-enqueued child lives on the repaired engine"
        );
        // The re-enqueue used the PERSISTED spec (the never-claimed child's
        // own origin), so the new job's shape matches child 50043's.
        let fresh_snap = engine.snapshot(fresh).expect("fresh job");
        let _ = fresh_snap; // shape law asserted via the snapshot kind below
        assert_eq!(
            fresh_snap.kind,
            crate::engine::JobKind::Move,
            "the re-enqueued child re-materialized from the persisted spec"
        );
        // The map holds the full grouping; derive counts live children.
        let snap = engine.batch_snapshot(9201).expect("batch rehydrated");
        assert_eq!(snap.children_total, 3);
        // ...and the per-child views are NO LONGER SHRUNK: live + adopted.
        let views = engine.batch_child_snapshots(9201).expect("child views");
        assert_eq!(
            views.len(),
            3,
            "live shell + adopted settled + fresh re-enqueue all visible"
        );
        assert!(
            views
                .iter()
                .any(|v| v.id == 50041 && v.state == crate::engine::JobState::Done),
            "the settled child's adopted Done row rides the view"
        );
        // Registry id minting continues above the max ROW id.
        drop(engine);
        let engine2 = registry_engine(false);
        let s = move_spec_child(1, "after-boot");
        let j = engine2.inner.enqueue(s.clone());
        let bid = engine2
            .register_batch(
                crate::engine::BatchKind::DirectoryMove,
                "post".into(),
                vec![(j, s.clone())],
                "docs".into(),
                "docs/".into(),
                Vec::new(),
            )
            .expect("register after repair");
        assert!(
            bid > 9201,
            "batch ids continue above the highest persisted row, got {bid}"
        );
    }

    #[test]
    fn unknown_batch_kind_drops_loud_at_boot() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine0 = registry_engine(false);
        shared_db()
            .with_sql(|db| {
                db.upsert_transfer_batch(&crate::db::BatchRecord {
                    batch_id: 9301,
                    // A Display-label relic: reworded labels must never
                    // orphan a row's meaning — unknown tokens fail loud and
                    // the batch is DROPPED (never guessed against).
                    kind: "directory_rename".into(),
                    name: "orphan".into(),
                    root: "x".into(),
                    key_prefix: "x/".into(),
                    children: vec![(61001, "{\"connection_id\":1}".into())],
                    skipped: Vec::new(),
                })?;
                Ok(())
            })
            .expect("seed unknown-kind row");
        drop(engine0);
        let engine = registry_engine(false);
        assert!(
            engine.batch_snapshot(9301).is_none(),
            "an unknown kind token never resurrects as a live batch"
        );
    }

    #[test]
    fn copy_directory_fans_out_children_with_no_delete_leg() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let small_engine = Arc::new(TransferEngine::spawn(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
            BudgetConfig::default(),
            64,
        ));
        seed_row_with_len("4_zz_t016s3_copy_dir", "docs/a.txt", 150);
        seed_row_with_len("4_zz_t016s3_copy_dir", "docs/sub/b.bin", 2_000);
        let conn = small_engine.attach_session(session_with_part_sizes(100_000_000, 5_000_000));
        let batch = small_engine
            .enqueue_copy_directory(
                conn,
                "4_zz_t016s3_copy_dir".into(),
                "docs/",
                "docs2/",
                &HashMap::new(),
            )
            .expect("folder copy enqueues");
        let children = small_engine
            .batch_child_snapshots(batch)
            .expect("registered batch answers child snapshots");
        assert_eq!(children.len(), 2, "one child per cached row");
        // A copy child NEVER carries a delete leg — the source folder is
        // left untouched (oversized children slice server-side CopyLarge,
        // still without a delete leg). The registry's persisted child spec
        // carries the whole JobSpec: parse it back and assert.
        let records: Vec<crate::db::BatchRecord> = shared_db()
            .with(|db| db.list_transfer_batches())
            .expect("batches load");
        let record = records
            .iter()
            .find(|r| r.batch_id == batch)
            .expect("our batch");
        let specs = record
            .children
            .iter()
            .map(|(_, json)| {
                let persisted: PersistedSpec = serde_json::from_str(json).expect("child spec json");
                crate::engine::spec_from_persisted(&persisted).expect("spec round-trip")
            })
            .collect::<Vec<_>>();
        let mut dests: Vec<(String, bool)> = specs
            .iter()
            .map(|spec| match spec {
                JobSpec::CopyMove {
                    dest_file_name,
                    delete_source,
                    ..
                } => (dest_file_name.clone(), *delete_source),
                other => panic!("unexpected spec: {other:?}"),
            })
            .collect();
        dests.sort();
        assert_eq!(
            dests
                .iter()
                .map(|(dest, _)| dest.clone())
                .collect::<Vec<_>>(),
            vec!["docs2/a.txt".to_owned(), "docs2/sub/b.bin".to_owned()]
        );
        assert!(dests.iter().all(|(_, delete)| !delete), "no delete leg");
        let snap = small_engine
            .batch_snapshot(batch)
            .expect("aggregate answers");
        assert_eq!(snap.kind, crate::engine::BatchKind::DirectoryCopy);
    }

    #[test]
    fn copy_directory_leaf_renames_keep_the_subtree_mirror() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let small_engine = Arc::new(TransferEngine::spawn(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
            BudgetConfig::default(),
            64,
        ));
        seed_row_with_len("4_zz_t016s3_copy_ren", "assets/a.txt", 150);
        seed_row_with_len("4_zz_t016s3_copy_ren", "assets/sub/a.txt", 150);
        let conn = small_engine.attach_session(session_with_part_sizes(100_000_000, 5_000_000));
        let mut renames = HashMap::new();
        // The SAME leaf collides in the root and in the subfolder — each
        // keeps its directory part, only the leaf swaps ("name (1).ext",
        // T016 4b auto-rename minting is a facade/UI concern).
        renames.insert("a.txt".to_owned(), "a (1).txt".to_owned());
        renames.insert("sub/a.txt".to_owned(), "a (1).txt".to_owned());
        let batch = small_engine
            .enqueue_copy_directory(
                conn,
                "4_zz_t016s3_copy_ren".into(),
                "assets/",
                "raw/",
                &renames,
            )
            .expect("renamed folder copy enqueues");
        // Bound to nothing: the batch child-snapshots accessor exists; the
        // leaf assertions read the persisted specs below.
        let _ = small_engine
            .batch_child_snapshots(batch)
            .expect("child snapshots");
        let records: Vec<crate::db::BatchRecord> = shared_db()
            .with(|db| db.list_transfer_batches())
            .expect("batches load");
        let record = records
            .iter()
            .find(|r| r.batch_id == batch)
            .expect("our batch");
        let mut dests: Vec<String> = record
            .children
            .iter()
            .map(|(_, json)| {
                let persisted: PersistedSpec = serde_json::from_str(json).expect("child spec json");
                match crate::engine::spec_from_persisted(&persisted).expect("spec") {
                    JobSpec::CopyMove { dest_file_name, .. } => dest_file_name,
                    other => panic!("unexpected spec: {other:?}"),
                }
            })
            .collect();
        dests.sort();
        assert_eq!(
            dests,
            vec!["raw/a (1).txt".to_owned(), "raw/sub/a (1).txt".to_owned()]
        );
    }

    #[test]
    fn batch_child_snapshots_answer_none_for_unknown_ids() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let small_engine = Arc::new(TransferEngine::spawn(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
            BudgetConfig::default(),
            64,
        ));
        assert!(small_engine.batch_child_snapshots(99_999).is_none());
    }

    // ---- T029 s3: planned directory downloads — decisions at enqueue ----

    fn seed_plan_rows(bucket: &str, rows: &[(&str, u64)]) {
        crate::test_support::test_data_dir();
        shared_db()
            .with_sql(|db| {
                db.upsert_bucket(&crate::db::BucketCacheRow {
                    bucket_id: bucket.to_owned(),
                    bucket_name: format!("{bucket}-name"),
                    bucket_type: "allPrivate".to_owned(),
                    revision: 1,
                })?;
                for (key, len) in rows {
                    db.upsert_object(
                        bucket,
                        &crate::db::ObjectCacheRow {
                            original_key: (*key).to_owned(),
                            file_id: format!("4_{bucket}_{}", key.replace('/', "_")),
                            content_length: *len,
                            content_sha1: "deadbeef".to_owned(),
                            content_type: "application/octet-stream".to_owned(),
                            upload_timestamp: 0,
                        },
                    )?;
                }
                Ok(())
            })
            .expect("seed plan rows");
    }

    #[test]
    fn planned_download_skips_children_and_names_the_batch() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        seed_plan_rows(
            "4_zz_t029s3_skip",
            &[("docs/a.txt", 12), ("docs/b.txt", 34)],
        );
        let dest = std::env::temp_dir().join(format!("t029s3-skip-{}", std::process::id()));
        std::fs::create_dir_all(&dest).unwrap();
        let mut decisions = HashMap::new();
        decisions.insert("docs/a.txt".to_owned(), DirectoryChildAction::Download);
        decisions.insert("docs/b.txt".to_owned(), DirectoryChildAction::Skip);
        let out = engine
            .enqueue_download_directory_planned(
                conn,
                "4_zz_t029s3_skip".into(),
                "docs/",
                &dest,
                &decisions,
            )
            .expect("planned enqueue");
        assert_eq!((out.queued, out.skipped), (1, 1));
        let batch_id = out.batch_id.expect("queued > 0 means a batch exists");
        assert_eq!(engine.batch_children(batch_id).len(), 1);
        let name = &engine
            .batch_snapshots()
            .into_iter()
            .find(|b| b.id == batch_id)
            .expect("batch registered")
            .name;
        // Slice 4 honesty: the skipped count rides the batch name — the
        // skipped child exists as NO job row.
        assert!(
            name.contains("1 skipped (already had them)"),
            "batch name must carry the skipped count, got: {name}"
        );
        let _ = std::fs::remove_dir_all(&dest);
    }

    // T029 s4 — the skipped child is per-child truth in three places: the
    // live batch view, the persisted ledger row, and the boot rebuild. A
    // skip must never again be only a count in a name.
    #[test]
    fn planned_download_skipped_children_ride_the_batch_record() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(101));
        seed_plan_rows(
            "4_zz_t029s4_skipped_children",
            &[("docs/a.txt", 12), ("docs/b.txt", 34)],
        );
        let dest = std::env::temp_dir().join(format!("t029s4-skip-{}", std::process::id()));
        std::fs::create_dir_all(&dest).unwrap();
        let mut decisions = HashMap::new();
        decisions.insert("docs/a.txt".to_owned(), DirectoryChildAction::Skip);
        decisions.insert("docs/b.txt".to_owned(), DirectoryChildAction::Download);
        let out = engine
            .enqueue_download_directory_planned(
                conn,
                "4_zz_t029s4_skipped_children".into(),
                "docs/",
                &dest,
                &decisions,
            )
            .expect("planned enqueue");
        let batch_id = out.batch_id.expect("one queued child means a batch exists");
        let skipped_truth = vec![crate::engine::SkippedChild {
            rel_path: "a.txt".to_owned(),
            content_length: 12,
        }];
        // Live view: verbatim from the walk (rel path + would-have-landed
        // size), not just the aggregate count in the name.
        let snap = engine.batch_snapshot(batch_id).expect("registered");
        assert_eq!(snap.skipped, skipped_truth);
        // Persisted ledger: the truth survives the process.
        let rows = shared_db()
            .with_sql(|db| db.list_transfer_batches())
            .expect("ledger read");
        let row = rows
            .iter()
            .find(|r| r.batch_id == batch_id)
            .expect("batch row");
        assert_eq!(row.skipped, vec![("a.txt".to_owned(), 12)]);
        // Boot rebuild: a fresh engine loads the ledger and the view keeps
        // the skipped children (durable, never live-only).
        drop(engine);
        let engine2 = small_engine();
        let snap2 = engine2
            .batch_snapshot(batch_id)
            .expect("rehydrated batch view");
        assert_eq!(snap2.skipped, skipped_truth);
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn planned_download_requires_every_walked_key_decided() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Boot repair replays persisted batches whose children never
        // became durable (T016 slice 3): the virgin-assert below must not
        // see a prior test's re-enqueued batches — start from empty
        // transfer tables (flake 2026-12-09, sibling of the all-skipped
        // fix; batches_before stays the honest post-boot baseline).
        crate::test_support::wipe_engine_transfer_tables();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        seed_plan_rows(
            "4_zz_t029s3_undecided",
            &[("docs/a.txt", 12), ("docs/b.txt", 34)],
        );
        let dest = std::env::temp_dir().join(format!("t029s3-undecided-{}", std::process::id()));
        std::fs::create_dir_all(&dest).unwrap();
        let mut decisions = HashMap::new();
        decisions.insert("docs/a.txt".to_owned(), DirectoryChildAction::Download);
        // The durable batch history is shared across the test process — the
        // no-side-effect claim is "no NEW batch", not an empty ledger.
        let batches_before = engine.batch_snapshots().len();
        let err = engine
            .enqueue_download_directory_planned(
                conn,
                "4_zz_t029s3_undecided".into(),
                "docs/",
                &dest,
                &decisions,
            )
            .expect_err("a walked key without a decision must fail loud");
        assert!(
            err.to_string().contains("no decision"),
            "the refusal must tell the user to reopen: {err}"
        );
        // Plan failures leave nothing behind: no jobs, no new batch id ever
        // handed out (plan-then-fire law).
        assert!(engine.snapshots().is_empty());
        assert_eq!(engine.batch_snapshots().len(), batches_before);
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn planned_download_save_as_new_mints_frozen_at_enqueue() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        seed_plan_rows("4_zz_t029s3_mint", &[("docs/a.txt", 12)]);
        let dest = std::env::temp_dir().join(format!("t029s3-mint-{}", std::process::id()));
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("a.txt"), b"local").unwrap();
        std::fs::write(dest.join("a (1).txt"), b"local too").unwrap();
        let mut decisions = HashMap::new();
        decisions.insert("docs/a.txt".to_owned(), DirectoryChildAction::SaveAsNew);
        let out = engine
            .enqueue_download_directory_planned(
                conn,
                "4_zz_t029s3_mint".into(),
                "docs/",
                &dest,
                &decisions,
            )
            .expect("planned enqueue");
        let batch_id = out.batch_id.expect("minted children enqueue");
        let child = &engine.batch_child_snapshots(batch_id).unwrap()[0];
        // The display name is the minted LOCAL name (a (2) — both a.txt and
        // a (1).txt existed when the gate minted), so the transfer view
        // tells the truth about what appears on disk. The key here is flat
        // under `docs/`, so the minted rel is the leaf alone.
        assert_eq!(child.name, "a (2).txt");
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn planned_download_all_skipped_enqueues_nothing() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        // Boot repair replays persisted batches whose children never
        // became durable (T016 slice 3): a prior test's batch row can
        // re-enqueue as live jobs at THIS boot. This test is the one that
        // asserts a virgin engine, so start from empty transfer tables
        // (flake 2026-12-09).
        crate::test_support::wipe_engine_transfer_tables();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        seed_plan_rows("4_zz_t029s3_allskip", &[("docs/a.txt", 12)]);
        let dest = std::env::temp_dir().join(format!("t029s3-allskip-{}", std::process::id()));
        std::fs::create_dir_all(&dest).unwrap();
        let mut decisions = HashMap::new();
        decisions.insert("docs/a.txt".to_owned(), DirectoryChildAction::Skip);
        let out = engine
            .enqueue_download_directory_planned(
                conn,
                "4_zz_t029s3_allskip".into(),
                "docs/",
                &dest,
                &decisions,
            )
            .expect("planned enqueue");
        assert_eq!(out.queued, 0);
        assert_eq!(out.skipped, 1);
        assert!(
            out.batch_id.is_none(),
            "no batch may exist when every child was skipped"
        );
        assert!(engine.snapshots().is_empty());
        let _ = std::fs::remove_dir_all(&dest);
    }

    #[test]
    fn preview_download_directory_maps_mirrored_rels() {
        let _eng_db_lock = crate::test_support::engine_test_lock();
        let engine = small_engine();
        let conn = engine.attach_session(fake_session(100));
        // Rows sort by key: `x/a<b.txt` (`<` = 0x3C) precedes `x/a_b.txt`
        // (`_` = 0x5F); both sanitize to `a_b.txt` so the walk's taken set
        // must number the second — the preview shows the SAME rel the
        // enqueue walk will write.
        seed_plan_rows("4_zz_t029s3_preview", &[("x/a<b.txt", 3), ("x/a_b.txt", 5)]);
        let preview = engine
            .preview_download_directory(conn, "4_zz_t029s3_preview".into(), "x/")
            .expect("preview");
        let rels: Vec<String> = preview
            .children
            .iter()
            .map(|c| c.rel_path.clone())
            .collect();
        assert_eq!(rels, vec!["a_b.txt".to_owned(), "a_b-1.txt".to_owned()]);
        assert_eq!(preview.children[0].content_length, 3);
        assert_eq!(preview.children[1].content_length, 5);
    }
}
