use serde::Deserialize;

/// Wire shape of every B2 error body: `{"status": <int>, "code": "...", "message": "..."}`.
/// Verified live (docs/contract_b2_behaviour.md — error envelope section).
#[derive(Debug, Deserialize)]
pub(crate) struct B2ApiError {
    pub status: u16,
    pub code: String,
    pub message: String,
}

/// Error taxonomy v0 — one variant per *handling decision*, not per HTTP code.
///
/// Ported from the harness prototype's hand-written enum onto `thiserror`
/// (T004's hand-rolled `Display`/`Error::source` impls are exactly what the
/// derive generates — written once the hard way so the macro is legible).
///
/// Trimmed vs. the prototype on purpose: `MissingEnv` and `Io` were app-shell
/// concerns (this client never reads env or the filesystem), and
/// `InvalidResponse` triggers on header-parsing calls that don't exist yet
/// (slice 2+). Variants return when something needs to *handle* them.
#[derive(Debug, thiserror::Error)]
pub enum B2Error {
    /// B2 answered with a (well-formed or synthesized) error body.
    #[error("b2 error {status} ({code}): {message}")]
    B2 {
        status: u16,
        code: String,
        message: String,
    },
    /// Transport failure: connection, timeout, TLS, or a body that failed to decode.
    #[error("http failure")]
    Http(#[from] reqwest::Error),
}
