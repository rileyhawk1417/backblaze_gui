# T002 — FFI spike: desktop (FRB v2 streaming progress + boundary panic answer)

- **Status:** `in-progress` (started 2026-11-23; FRB-first trial per review doc D3; desktop = this repo's Linux host per platform order)
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md) — needs the workspace + bridge crate slot

## Goal

Prove the FFI path works on the Linux desktop with a real streaming-progress wire-up, and answer the boundary-panic question with evidence. This is the desktop half of the D3 spike (decision itself recorded in T003).

## Approach

- `flutter_rust_bridge` v2 initialized in `bridge` per review doc D3; alternative (manual C ABI) only trialed if FRB blocks within a day.
- Spike surface: one `async fn` (e.g. `hash_file`) → Dart `Future`; one Rust stream emitting incremental progress ticks (e.g. a checksum over a large file) → Dart `Stream` rendered in a stub Flutter widget.
- **Boundary panic behavior (D2.a item 1, desktop evidence):** a deliberately panicking function behind `catch_unwind`; verify the panic converts to an error event/code and the Dart side keeps working.
- Record measured friction (codegen loop time, rebuild ergonomics, version pinning state) in the task file or review doc — T003 aggregates both spikes into the D3 decision.

## Done-conditions

- [ ] Streaming progress visible live in the Flutter app from a Rust async stream
- [ ] Panic-at-boundary converts to an error the Dart side receives (no app crash)
- [ ] Evidence (friction notes, versions, timings) recorded in `plan_review_01.md` D3 section

