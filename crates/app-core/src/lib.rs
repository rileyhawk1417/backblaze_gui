//! `app-core` — platform-neutral application core: transfer engine, DB,
//! credentials vault, events, connection management, capabilities config.
//!
//! Consumed by `bridge` (FFI/Dart), the future CLI (T027), and — on Android —
//! a Kotlin foreground service host (T022). Nothing here may depend on any UI
//! framework (plan §4; D2 core-as-a-service invariant lives in the engine).

pub mod capabilities;
pub mod connection;
pub mod engine;

pub use capabilities::AppCapabilities;
pub use connection::{
    Connection, ConnectionError, ConnectionProfile, DownloadPayload, FileListing,
};
pub use engine::{EngineHandle, JobSpec, RetryPolicy, TransferOpExecutor};
