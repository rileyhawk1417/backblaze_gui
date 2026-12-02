//! Thin Backblaze B2 Native API client.
//!
//! Scope law (D1): HTTP, DTOs, errors — nothing else. No app types, no
//! database, no filesystem access. The behavior contract this crate implements
//! is `docs/contract_b2_behaviour.md`; the locked fixtures backing it live in
//! `crates/harness/fixtures/` (capture-once, redacted at capture time).
//!
//! One `B2Session` holds credentials, the parsed authorize response (behind a
//! lock — the only mutable state a session has is refreshing itself), and a
//! shared HTTP client. Call families live in their own modules: `files`
//! (upload/list/info/delete/hide/copy), `downloads` (third-host GET and
//! download authorization), `large_files` (start/part/finish/cancel + the
//! unfinished listing), `buckets` (admin set, capability-gated upstream).
//!
//! Slice-3 policies: 401 → replay-once re-auth; 429/503 → bounded
//! `Retry-After` backoff.

pub mod buckets;
pub mod downloads;
pub mod error;
pub mod files;
pub mod large_files;
pub mod session;
pub mod types;

/// In-crate error-flow suite (mock control laws) — test-only, never a public
/// surface.
#[cfg(test)]
mod error_flows;

pub use error::B2Error;
pub use session::B2Session;
