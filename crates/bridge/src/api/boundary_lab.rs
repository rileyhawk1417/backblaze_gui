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

/// Crossing 7 — headless C ABI seam (T022 prep rider): a plain `#[no_mangle]`
/// `extern "C"` echo that needs NO dart isolate and NO flutter engine, so an
/// android process (app_process/JNI shim, C binary, later a foreground service)
/// can load `libbridge.so` and make one call without FRB's wire ABI.
/// JSON contract: `{"ok":true,"echo":<input>}` in; never panics (returns
/// `{"ok":false,"error":"<msg>"}`); caller frees the returned buffer via
/// `boundary_lab_headless_json_free`.
///
/// # Safety
///
/// `input` must be a valid, nul-terminated C string pointer that stays
/// valid for the duration of the call (the function does not retain it).
// `frb(ignore)` — pure C ABI (T022 crossing 7); FRB 2.13.0's parser
// cannot read Rust-2024 `#[unsafe(no_mangle)]` attributes and the seam has
// no Dart surface. Codegen skips it; cargokit builds it as-is.
#[flutter_rust_bridge::frb(ignore)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boundary_lab_headless_json(
    input: *const libc::c_char,
) -> *mut libc::c_char {
    let result = (|| -> Result<serde_json::Value, Box<dyn std::error::Error>> {
        let cstr = unsafe { std::ffi::CStr::from_ptr(input).to_str()? };
        let value: serde_json::Value = serde_json::from_str(cstr)?;
        Ok(serde_json::json!({ "ok": true, "echo": value }))
    })()
    .unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e.to_string() }));
    match serde_json::to_string(&result) {
        Ok(s) => duplicate_c_string(&s),
        Err(e) => duplicate_c_string(&format!(
            "{{\"ok\":false,\"error\":\"serialize failed: {e}\"}}"
        )),
    }
}

/// Caller frees the buffer boundary_lab_headless_json returned.
///
/// # Safety
///
/// `ptr` must be a pointer previously returned by
/// `boundary_lab_headless_json` (freed exactly once); null is a no-op.
#[flutter_rust_bridge::frb(ignore)] // C ABI (see boundary_lab_headless_json above).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn boundary_lab_headless_json_free(ptr: *mut libc::c_char) {
    if !ptr.is_null() {
        unsafe { drop(std::ffi::CString::from_raw(ptr)) };
    }
}

fn duplicate_c_string(s: &str) -> *mut libc::c_char {
    match std::ffi::CString::new(s) {
        Ok(c) => c.into_raw(),
        Err(_) => {
            const FALLBACK: &[u8] = b"{\"ok\":false,\"error\":\"internal nul\"}\0";
            unsafe {
                let buf = libc::malloc(FALLBACK.len()) as *mut libc::c_char;
                std::ptr::copy_nonoverlapping(
                    FALLBACK.as_ptr() as *const libc::c_char,
                    buf,
                    FALLBACK.len(),
                );
                buf
            }
        }
    }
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

    #[test]
    fn headless_json_echoes_and_never_panics() {
        let input = std::ffi::CString::new("{\"k\":\"v\",\"n\":3}")
            .expect("c-string literal has no interior nul");
        // SAFETY: test passes a valid nul-terminated c-string pointer
        let out = unsafe { boundary_lab_headless_json(input.as_ptr()) };
        assert!(!out.is_null(), "headless echo must return a buffer");
        let echoed = unsafe { std::ffi::CStr::from_ptr(out) }
            .to_str()
            .expect("returned buffer must be valid utf8")
            .to_string();
        unsafe { boundary_lab_headless_json_free(out) };
        let value: serde_json::Value = serde_json::from_str(&echoed).expect("echo must be json");
        assert_eq!(value["ok"], serde_json::json!(true));
        assert_eq!(value["echo"]["k"], serde_json::json!("v"));
        assert_eq!(value["echo"]["n"], serde_json::json!(3));
        // garbage input answers a json error object, not a panic
        let bad = std::ffi::CString::new("not json").unwrap();
        let out = unsafe { boundary_lab_headless_json(bad.as_ptr()) };
        let bad_out = unsafe { std::ffi::CStr::from_ptr(out) }
            .to_str()
            .expect("error buffer valid utf8")
            .to_string();
        unsafe { boundary_lab_headless_json_free(out) };
        assert!(
            bad_out.contains("\"ok\":false"),
            "garbage in -> ok:false out"
        );
    }
}
