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

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

use b2_client::session::B2Session;

use crate::connection::runtime;
use crate::engine::{
    BudgetConfig, Budgets, ConnectionId, EngineHandle, JobId, JobSnapshot, JobSpec, PartSlice,
    PayloadSource, RetryPolicy, TransferEvent,
};
use crate::transport::{Connections, TransportExecutor};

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

/// A running engine bound to its live connection registry.
pub struct TransferEngine {
    inner: EngineHandle<TransportExecutor>,
    connections: Arc<Connections>,
    next_connection_id: AtomicU64,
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
        let connections = Arc::new(Connections::new());
        let executor = TransportExecutor::new(Arc::clone(&connections));
        // EngineHandle boot needs a reactor context for its tokio::spawn —
        // boot it inside the global runtime and hand the handle back
        // through a channel (the spawned task ends immediately; the
        // engine's own tasks keep the runtime alive).
        let (tx, rx) = mpsc::channel::<EngineHandle<TransportExecutor>>();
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
            let _ = tx.send(ret);
        });
        let inner = rx.recv().expect("engine boot task must send its handle");
        Arc::new(Self {
            inner,
            connections,
            next_connection_id: AtomicU64::new(1),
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
        let size = std::fs::metadata(source_path)
            .map_err(|e| EngineFacadeError::Io {
                what: format!("{}: {e}", source_path.display()),
            })?
            .len();
        // Auth snapshot is a local lock read — no wire call, no block_on.
        let session = self
            .connections
            .session(connection_id)
            .ok_or(EngineFacadeError::UnknownConnection { connection_id })?;
        let storage = runtime().block_on(session.storage_api());

        let spec = if size <= storage.recommended_part_size {
            JobSpec::Upload {
                connection_id,
                bucket_id,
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
                bucket_id,
                file_name,
                content_type,
                source: PayloadSource::File(source_path.to_path_buf()),
                plan: plan.into(),
                expected_sha1,
            }
        };
        Ok(self.inner.enqueue(spec))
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

    #[test]
    fn small_upload_accepted_with_spec_derived_totals() {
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
        assert!(std::ptr::eq(engine(), engine()));
    }
}
