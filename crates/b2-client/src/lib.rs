//! Thin Backblaze B2 Native API client.
//!
//! Scope law (D1): HTTP, DTOs, errors — nothing else. No app types, no
//! database, no filesystem access. The behavior contract this crate implements
//! is `docs/contract_b2_behaviour.md`; the locked fixtures backing it live in
//! `crates/harness/fixtures/` (capture-once, redacted at capture time).
//!
//! One `B2Session` holds credentials, the parsed authorize response (behind a
//! lock — the only mutable state a session has is refreshing itself), and a
//! shared HTTP client.

pub mod error;
pub mod session;
pub mod types;

pub use error::B2Error;
pub use session::B2Session;
