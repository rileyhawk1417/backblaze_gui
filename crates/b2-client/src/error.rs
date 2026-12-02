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
/// `InvalidResponse` returned in slice 3 when the first header-parsing call
/// (downloads: contract in response headers) needed to *handle* a missing
/// required header. `retry_after` is a datum, not a new variant: 429/503
/// responses carry `Retry-After`, and the retry policy in `post_json` needs
/// it to honor the server's backoff instead of guessing.
#[derive(Debug, thiserror::Error)]
pub enum B2Error {
    /// B2 answered with a (well-formed or synthesized) error body.
    #[error("b2 error {status} ({code}): {message}")]
    B2 {
        status: u16,
        code: String,
        message: String,
        /// Parsed `Retry-After` header (seconds) on 429/503 responses, if sent.
        retry_after: Option<u64>,
    },
    /// Transport failure: connection, timeout, TLS, or a body that failed to decode.
    #[error("http failure")]
    Http(#[from] reqwest::Error),
    /// The wire answered but the answer violates the contract (e.g. a
    /// required `x-bz-*` response header is missing on a download).
    #[error("malformed response from b2: {what}")]
    InvalidResponse { what: &'static str },
}
