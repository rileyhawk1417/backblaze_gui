//! T010 slice-1 headless proof (D2): the transfer engine runs as a library
//! inside a plain tokio process — no Flutter, no bridge, no UI. This is the
//! exact hosting shape the Android foreground service (T022) will use.
//!
//! Run: cargo run -p app-core --example engine_smoke

use std::sync::Arc;
use std::time::Duration;

use sha1::{Digest, Sha1};

use app_core::ConnectionError;
use app_core::engine::{
    BudgetConfig, Budgets, EngineHandle, JobSpec, OpFuture, OpReceipt, PayloadSource,
    ProgressReporter, RetryPolicy, TransferEvent, TransferOp, TransferOpExecutor,
};

/// Minimal fake transport: simulates a 40 ms upload per op so the run has
/// observable progress waves. Kept in the example itself to emphasize that
/// the engine core is client-agnostic (D1) — nothing here imports b2-client.
struct SlowUploads;

impl TransferOpExecutor for SlowUploads {
    fn execute(&self, op: TransferOp, _progress: ProgressReporter) -> OpFuture {
        Box::pin(async move {
            let TransferOp::UploadSmall {
                file_name, payload, ..
            } = op
            else {
                return Err(ConnectionError::InvalidResponse {
                    what: "smoke example only uploads".into(),
                });
            };
            tokio::time::sleep(Duration::from_millis(40)).await;
            let mut hasher = Sha1::new();
            hasher.update(&*payload);
            Ok(OpReceipt::Uploaded {
                file_id: format!("4_smoke_{file_name}"),
                sha1: hex::encode(hasher.finalize()),
                bytes: payload.len() as u64,
            })
        })
    }
}

#[tokio::main]
async fn main() {
    let engine: EngineHandle<SlowUploads> = EngineHandle::start(
        SlowUploads,
        Budgets::new(BudgetConfig::default()),
        RetryPolicy::default(),
        256,
    );

    // Attach before any job — snapshot-on-attach then live tail (D2 law:
    // a subscriber appearing or vanishing never affects the engine).
    let (_snapshots, mut rx) = engine.subscribe();

    let mut jobs = Vec::new();
    for conn in [1u64, 2, 3] {
        for part in 0..2 {
            let payload = vec![conn as u8; 1_000];
            let spec = JobSpec::Upload {
                connection_id: conn,
                bucket_id: "smoke-bucket".into(),
                file_name: format!("conn{conn}-part{part}.bin"),
                content_type: "application/octet-stream".into(),
                source: PayloadSource::Memory(Arc::new(payload)),
                expected_sha1: None, // engine verifies against the payload
            };
            jobs.push((conn, engine.enqueue(spec)));
        }
    }
    println!("enqueued {} jobs across 3 connections", jobs.len());

    for (conn, id) in &jobs {
        let snap = engine.settled(*id).await;
        println!(
            "conn {conn} job {id}: {:?} ({:?})",
            snap.state, snap.outcome
        );
    }

    // Drain whatever tail events arrived.
    let events = drain(&mut rx);
    let state_changes = events
        .iter()
        .filter(|e| matches!(***e, TransferEvent::StateChanged { .. }))
        .count();
    println!(
        "observed {} tail events ({state_changes} state changes) — engine stayed live while nobody watched the rest",
        events.len()
    );

    let all_done = engine
        .snapshots()
        .iter()
        .all(|s| s.outcome == Some(app_core::engine::JobOutcome::Completed));
    assert!(all_done, "every job must settle Done(Completed)");
    println!("engine_smoke: OK — 6/6 completed, headless, no UI");
}

fn drain(rx: &mut tokio::sync::broadcast::Receiver<Arc<TransferEvent>>) -> Vec<Arc<TransferEvent>> {
    let mut events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        events.push(ev);
    }
    events
}
