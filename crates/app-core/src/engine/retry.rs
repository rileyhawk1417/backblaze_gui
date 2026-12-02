//! Retry policy (T010 slice 1) — plan §9 per-API law, engine-side half.
//!
//! **Never double-retry:** the b2-client session already retries 429/503
//! with Retry-After (bounded) and re-auths + replays on 401
//! `expired_auth_token`. By the time an error reaches the engine it IS
//! exhausted-at-the-source. So the engine retries only:
//! - `Transport` (connect/timeout/TLS) — infrastructure flake,
//! - B2 `5xx` — server-side transient,
//! - anything carrying an explicit `retry_after` (rate budget style).
//!
//! and fails loud immediately (single attempt, no retry) on:
//! - `InvalidResponse` — wire-contract violation (never guesses),
//! - B2 `400`/`401`/`403` — caller error / auth / forbidden: replaying
//!   cannot help, and 401-without-`expired_auth_token`-code semantics is
//!   the client's problem already surfaced,
//! - B2 other 4xx — same reason.
//!
//! Delay law: explicit `retry_after` seconds clamped to `[1, 30]` (matches
//! the T007 slice-3 clamp); otherwise exponential `base * 2^(attempt-1)`,
//! clamped to `max_delay`.

use std::time::Duration;

use crate::ConnectionError;

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    /// Total op attempts before the job settles as `Failed`.
    /// `max_attempts = 4` → 1 original + 3 replays.
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
    /// Server `Retry-After` clamp window, in seconds.
    pub retry_after_min_s: u64,
    pub retry_after_max_s: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            max_attempts: 4,
            base_delay: Duration::from_millis(500),
            max_delay: Duration::from_secs(30),
            retry_after_min_s: 1,
            retry_after_max_s: 30,
        }
    }
}

impl RetryPolicy {
    /// Delay before the next attempt, or `None` when this error must settle
    /// the job as `Failed` right now (fail-loud taxonomy).
    ///
    /// `attempts_done` counts FAILED attempts for this op so far (first
    /// failure → 1). The result is `None` past exhaustion too.
    pub fn delay_for(&self, attempts_done: u32, err: &ConnectionError) -> Option<Duration> {
        if attempts_done >= self.max_attempts {
            return None;
        }
        match err {
            ConnectionError::InvalidResponse { .. } => None,
            ConnectionError::B2 {
                status,
                retry_after,
                ..
            } => {
                if *status == 400 || *status == 401 || *status == 403 {
                    return None; // caller error / auth / forbidden — fail loud
                }
                // An explicit Retry-After wins wherever retrying is legal
                // at all (covers 429 rate limits and 5xx with a server-
                // dictated wait), clamped to the policy window.
                if let Some(seconds) = retry_after {
                    return Some(self.clamped_retry_after(*seconds));
                }
                if *status >= 500 || *status == 429 {
                    return Some(self.exponential(attempts_done));
                }
                // Other B2 statuses (404, 409, …): deterministic outcomes —
                // replaying the identical request cannot change the answer.
                None
            }
            ConnectionError::Transport { .. } => {
                // Infrastructure flake: no server-dictated wait exists on
                // this error shape, so use plain exponential backoff.
                Some(self.exponential(attempts_done))
            }
        }
    }

    fn exponential(&self, attempts_done: u32) -> Duration {
        let exp = attempts_done.saturating_sub(1).min(31); // avoid shift overflow
        let base = self.base_delay.as_millis() as u64;
        let ms = base.checked_shl(exp).unwrap_or(u64::MAX);
        Duration::from_millis(ms.min(self.max_delay.as_millis() as u64))
    }

    fn clamped_retry_after(&self, seconds: u64) -> Duration {
        let s = seconds.clamp(self.retry_after_min_s, self.retry_after_max_s);
        Duration::from_secs(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b2(status: u16, retry_after: Option<u64>) -> ConnectionError {
        ConnectionError::B2 {
            status,
            code: "e".into(),
            message: "m".into(),
            retry_after,
        }
    }

    #[test]
    fn retry_after_is_clamped_to_window() {
        let p = RetryPolicy::default();
        assert_eq!(
            p.delay_for(1, &b2(429, Some(1))),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            p.delay_for(1, &b2(429, Some(90))),
            Some(Duration::from_secs(30))
        );
    }

    #[test]
    fn exponential_backoff_is_monotone_then_capped() {
        // Long-lived policy so capping is reachable before exhaustion.
        let p = RetryPolicy {
            max_attempts: 32,
            ..RetryPolicy::default()
        };
        let d1 = p.delay_for(
            1,
            &ConnectionError::Transport {
                message: "t".into(),
            },
        );
        let d2 = p.delay_for(
            2,
            &ConnectionError::Transport {
                message: "t".into(),
            },
        );
        let d3 = p.delay_for(
            8,
            &ConnectionError::Transport {
                message: "t".into(),
            },
        );
        assert_eq!(d1, Some(Duration::from_millis(500)));
        assert_eq!(d2, Some(Duration::from_millis(1000)));
        assert_eq!(d3, Some(Duration::from_secs(30)), "capped at max_delay");
        // At the default horizon exhaustion wins over capping.
        assert_eq!(
            RetryPolicy::default().delay_for(
                4,
                &ConnectionError::Transport {
                    message: "t".into()
                }
            ),
            None
        );
    }

    #[test]
    fn exhaustion_returns_none() {
        let p = RetryPolicy::default();
        assert_eq!(
            p.delay_for(
                4,
                &ConnectionError::Transport {
                    message: "t".into()
                }
            ),
            None
        );
    }

    #[test]
    fn fail_loud_taxonomy_never_retries() {
        let p = RetryPolicy::default();
        for err in [
            ConnectionError::InvalidResponse { what: "w".into() },
            b2(400, None),
            b2(401, None),
            b2(403, None),
            b2(404, None),
        ] {
            assert_eq!(
                p.delay_for(1, &err),
                None,
                "{err:?} must fail loud on first attempt"
            );
        }
    }

    #[test]
    fn server_5xx_backs_off() {
        let p = RetryPolicy::default();
        assert_eq!(
            p.delay_for(1, &b2(503, None)),
            Some(Duration::from_millis(500))
        );
        // 429 rate limits retry even without a Retry-After header.
        assert_eq!(
            p.delay_for(1, &b2(429, None)),
            Some(Duration::from_millis(500))
        );
        // And a server-dictated wait wins over the backoff when present.
        assert_eq!(
            p.delay_for(2, &b2(503, Some(3))),
            Some(Duration::from_secs(3))
        );
    }
}
