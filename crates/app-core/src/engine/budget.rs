//! Concurrency budgets (T010 slice 1) — plan §9 law: *one global Tokio
//! budget partitioned per connection, so a single account cannot starve the
//! others.*
//!
//! Acquisition order is fixed: **per-connection permit first, then the
//! global permit.** Per-connection FIFO queues cap any single account's
//! parallelism; the global semaphore caps the process. There is no
//! back-acquire, so no deadlock cycle exists. Fairness for *interleaving*
//! across connections (all three connections progress even when demand
//! exceeds the global budget) is tokio's FIFO fairness on the global
//! semaphore; tests prove the cap and no-starvation properties, not wire
//! ordering.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::job::ConnectionId;

#[derive(Debug, Clone, Copy)]
pub struct BudgetConfig {
    /// Whole-process upper bound on concurrently-running transfer ops.
    pub global: usize,
    /// Per-connection upper bound (never effective above `global`).
    pub per_connection: usize,
}

impl Default for BudgetConfig {
    fn default() -> Self {
        // Sane defaults, documented: 8 in flight process-wide, at most 4 per
        // account. Single-account installs see exactly `per_connection`.
        BudgetConfig {
            global: 8,
            per_connection: 4,
        }
    }
}

/// Two-level budget handle set. Not `Clone` on purpose: budgets belong to
/// exactly one engine instance.
pub struct Budgets {
    global: Arc<Semaphore>,
    per_connection: usize,
    conns: Mutex<HashMap<ConnectionId, Arc<Semaphore>>>,
}

impl Budgets {
    pub fn new(config: BudgetConfig) -> Budgets {
        Budgets {
            global: Arc::new(Semaphore::new(config.global)),
            per_connection: config.per_connection,
            conns: Mutex::new(HashMap::new()),
        }
    }

    /// Global budget from config — exposed for tests to assert cap math.
    pub fn global_permits(&self) -> usize {
        self.global.available_permits()
    }

    /// Acquire the two-level permit. Held in the caller's scope; dropping it
    /// releases both semaphores (no manual release paths — the engine's job
    /// task simply returns).
    pub async fn acquire(&self, connection: ConnectionId) -> BudgetPermit {
        let conn = {
            let mut conns = self.conns.lock().expect("engine: budgets mutex poisoned");
            conns
                .entry(connection)
                .or_insert_with(|| Arc::new(Semaphore::new(self.per_connection)))
                .clone()
        };
        let conn_permit = conn
            .acquire_owned()
            .await
            .expect("engine: conn semaphore closed");
        let global_permit = self
            .global
            .clone()
            .acquire_owned()
            .await
            .expect("engine: global semaphore closed");
        BudgetPermit {
            _conn_permit: conn_permit,
            _global_permit: global_permit,
        }
    }
}

/// Owned two-level permit pair; drops release everything.
pub struct BudgetPermit {
    _conn_permit: OwnedSemaphorePermit,
    _global_permit: OwnedSemaphorePermit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let cfg = BudgetConfig::default();
        assert!(cfg.global >= 2);
        assert!(cfg.per_connection >= 1);
        assert!(cfg.per_connection <= cfg.global);
    }

    #[tokio::test]
    async fn permits_release_on_drop() {
        let budgets = Budgets::new(BudgetConfig {
            global: 1,
            per_connection: 1,
        });
        assert_eq!(budgets.global_permits(), 1);
        {
            let _permit = budgets.acquire(1).await;
            assert_eq!(budgets.global_permits(), 0, "global drained while held");
        }
        assert_eq!(budgets.global_permits(), 1, "released on drop");
    }
}
