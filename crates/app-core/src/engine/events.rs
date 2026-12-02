//! Event bus (T010 slice 1) — the engine's one-way progress surface.
//!
//! Law (D2): attach/detach NEVER affects the engine. Events ride a bounded
//! `tokio::sync::broadcast` channel; zero receivers or a lagging receiver is
//! the subscriber's problem. Publishing with nobody listening is a plain
//! drop, not an error path.

use tokio::sync::broadcast;

use super::job::{ConnectionId, JobId, JobKind, JobOutcome, JobState};

#[derive(Debug, Clone)]
pub enum TransferEvent {
    /// Job accepted into the queue.
    Queued {
        job_id: JobId,
        connection_id: ConnectionId,
        name: String,
        kind: JobKind,
    },
    StateChanged {
        job_id: JobId,
        from: JobState,
        to: JobState,
    },
    /// Coarse progress — part/chunk boundaries, not bytes (the executor's
    /// `ProgressReporter` fires at op-defined checkpoints).
    Progress {
        job_id: JobId,
        bytes_done: u64,
        bytes_total: u64,
    },
    /// Operation attempt failed; the engine will replay after `delay_ms`.
    RetryScheduled {
        job_id: JobId,
        attempt: u32,
        delay_ms: u64,
        reason: String,
    },
    Completed {
        job_id: JobId,
        outcome: JobOutcome,
    },
    Failed {
        job_id: JobId,
        error: String,
    },
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<std::sync::Arc<TransferEvent>>,
}

impl EventBus {
    pub fn new(capacity: usize) -> EventBus {
        let (tx, _) = broadcast::channel(capacity.max(1));
        EventBus { tx }
    }

    /// Fire-and-forget publish (law: never blocks the pump, never errors on
    /// zero receivers — the event is dropped instead).
    pub fn publish(&self, event: std::sync::Arc<TransferEvent>) {
        let _ = self.tx.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<std::sync::Arc<TransferEvent>> {
        self.tx.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publishing_with_no_listeners_is_silent() {
        let bus = EventBus::new(8);
        // No subscribe() before this — must not panic or error.
        bus.publish(std::sync::Arc::new(TransferEvent::Completed {
            job_id: 1,
            outcome: JobOutcome::Completed,
        }));
    }

    #[tokio::test]
    async fn dropped_receiver_never_blocks_publisher() {
        let bus = EventBus::new(2);
        {
            let _rx = bus.subscribe(); // dropped at scope end
            bus.publish(std::sync::Arc::new(TransferEvent::Completed {
                job_id: 1,
                outcome: JobOutcome::Completed,
            }));
        }
        // Overflow the (2-capacity) buffer with the receiver gone.
        for _ in 0..32 {
            bus.publish(std::sync::Arc::new(TransferEvent::Completed {
                job_id: 2,
                outcome: JobOutcome::Completed,
            }));
        }
    }

    #[tokio::test]
    async fn laggard_receiver_sees_lag_error_not_hang() {
        let bus = EventBus::new(2);
        let mut rx = bus.subscribe();
        for _ in 0..8 {
            bus.publish(std::sync::Arc::new(TransferEvent::Completed {
                job_id: 1,
                outcome: JobOutcome::Completed,
            }));
        }
        // Lagged consumer receives an error (counting what it lost), not a
        // hang — the engine kept running through all of it.
        let mut lagged = false;
        for _ in 0..3 {
            match rx.try_recv() {
                Ok(_) => {}
                Err(broadcast::error::TryRecvError::Lagged(_)) => {
                    lagged = true;
                    break;
                }
                Err(broadcast::error::TryRecvError::Empty) => break,
                Err(broadcast::error::TryRecvError::Closed) => break,
            }
        }
        assert!(
            lagged,
            "expected a Lagged signal after overflowing the buffer"
        );
    }
}
