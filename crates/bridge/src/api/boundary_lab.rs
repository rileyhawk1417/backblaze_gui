//! T002 boundary lab — six FFI crossings, deliberately minimal.
//!
//! Spike stubs only: T012 replaces this file with production bindings.
//! Each crossing answers a D3/T002 question with evidence, not vibes:
//!   1. DTO echo            — plain struct round-trip
//!   2. Option/nested list  — cursor + entries shape (fake ListPage)
//!   3. Rust→Dart stream    — the D2 transfer-progress shape
//!   4. Typed error         - enum variants crossing as Dart exceptions
//!   5. Panic at boundary   — must become a Dart-received error, process alive
//!   6. Opaque handle + drop — Rust-owned object lifecycle visibility

use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use crate::frb_generated::StreamSink;

/// Spike DTO mirroring app_core's `AppCapabilities` field-for-field.
/// (Proving a *real* app-core type crosses is T012 work; the spike only
/// proves a plain DTO round-trips.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoundaryCaps {
    pub multi_connection: bool,
    pub version_management: bool,
    pub permanent_delete: bool,
    pub sharing_links: bool,
    pub deep_search: bool,
}

/// Crossing 1 — DTO echo (synchronous via #[frb(sync)]).
#[flutter_rust_bridge::frb(sync)]
pub fn echo_caps(caps: BoundaryCaps) -> BoundaryCaps {
    caps
}

/// Crossing 2 — fake directory page nested inside a page cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct EntryDto {
    pub path: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListPage {
    pub entries: Vec<EntryDto>,
    pub next_cursor: Option<i64>,
    pub truncated: bool,
}

/// Crossing 2 — cursor arithmetic proves Option + collections + nesting.
/// (sync mode: cheap local-shaped call)
#[flutter_rust_bridge::frb(sync)]
pub fn next_page_after(cursor: Option<i64>) -> ListPage {
    let base = cursor.unwrap_or(0).max(0) as u64;
    let mk_entry = |i: u64| EntryDto {
        path: format!("bucket/notes/file-{}.txt", base + i + 1),
        size_bytes: (base + i + 1) * 1024,
        is_dir: false,
    };
    ListPage {
        entries: vec![mk_entry(0), mk_entry(1), mk_entry(2)],
        next_cursor: Some((base + 3) as i64),
        truncated: false,
    }
}

/// Crossing 3 — the D2 transfer-progress shape: Rust pushes, Dart receives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressEvent {
    pub done: u32,
    pub total: u32,
}

/// Crossing 3 — a real (slow, observable) Rust→Dart stream. v2.13 stream
/// shape: the sink arrives as a parameter; the Rust side pushes from its
/// own thread. Wall-clock spacing (~`tick_ms`) is the live-visibility proof.
pub fn progress_stream(
    sink: StreamSink<ProgressEvent>,
    total_ticks: u32,
    tick_ms: u64,
) -> anyhow::Result<()> {
    thread::spawn(move || {
        for i in 1..=total_ticks {
            thread::sleep(Duration::from_millis(tick_ms));
            if sink
                .add(ProgressEvent {
                    done: i,
                    total: total_ticks,
                })
                .is_err()
            {
                break; // receiver gone (stream cancelled) — exit quietly
            }
        }
    });
    Ok(())
}

/// Crossing 4 — typed error taxonomy shape (T007 owns the real taxonomy).
#[derive(Debug)]
pub enum LabError {
    Forbidden(String),
    Throttled { retry_secs: u64 },
    Internal,
}

/// Crossing 4 — Ok on false, typed Forbidden on true.
pub fn fallible_step(should_fail: bool) -> Result<String, LabError> {
    if should_fail {
        Err(LabError::Forbidden("lab: access denied by design".into()))
    } else {
        Ok("step-ran".into())
    }
}

/// Crossing 5 — deliberates a panic; the boundary must turn it into a Dart
/// error event while the Rust runtime lives on.
pub fn panic_step() {
    panic!("lab: deliberate boundary panic");
}

/// Crossing 6 — Rust-owned opaque object; Dart never sees fields.
#[flutter_rust_bridge::frb(opaque)]
pub struct LabResource {
    _id: u64,
}

static RESOURCE_DROPS: AtomicU64 = AtomicU64::new(0);
static RESOURCE_NEXT_ID: AtomicU64 = AtomicU64::new(1);

impl Drop for LabResource {
    fn drop(&mut self) {
        RESOURCE_DROPS.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn create_lab_resource() -> LabResource {
    LabResource {
        _id: RESOURCE_NEXT_ID.fetch_add(1, Ordering::Relaxed),
    }
}

pub fn lab_resource_drop_count() -> u64 {
    RESOURCE_DROPS.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_is_identity() {
        let caps = BoundaryCaps {
            multi_connection: false,
            version_management: true,
            permanent_delete: true,
            sharing_links: false,
            deep_search: true,
        };
        assert_eq!(caps, echo_caps(caps));
    }

    #[test]
    fn page_cursor_advances() {
        let first = next_page_after(None);
        assert_eq!(first.entries.len(), 3);
        assert_eq!(first.entries[0].path, "bucket/notes/file-1.txt");
        assert_eq!(first.next_cursor, Some(3));
        let second = next_page_after(first.next_cursor);
        assert_eq!(second.entries[0].path, "bucket/notes/file-4.txt");
    }

    #[test]
    fn error_variant_travels() {
        match fallible_step(true) {
            Err(LabError::Forbidden(message)) => assert!(message.contains("denied")),
            _ => panic!("expected Forbidden variant"),
        }
        assert_eq!(fallible_step(false).unwrap(), "step-ran");
    }

    #[test]
    fn panic_is_catchable() {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(panic_step));
        assert!(
            result.is_err(),
            "panic_step must be catchable at the boundary"
        );
    }

    #[test]
    fn resource_drop_counts_once() {
        assert_eq!(lab_resource_drop_count(), 0);
        drop(create_lab_resource());
        assert_eq!(lab_resource_drop_count(), 1);
    }
}
