# T003 — D3 decision: FFI mechanism (desktop evidence; Android spike deferred)

- **Status:** `not-started` (desktop spike evidence complete, waiting in [T002](T002-ffi-spike-desktop.md) — this task is unblocked; Android spike rider runs with T022 per platform order)
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** [T002](T002-ffi-spike-desktop.md) — aggregates T002's evidence into the decision

## Goal

Record the D3 decision (FRB v2 vs manual C ABI escape hatch) into `plan_review_01.md`, gating T012. Per the platform-order decision (2026-11-23: Linux → Windows → Android), this is now decided from **desktop evidence alone**; the Android leg moved to T022 prep.

## Approach

- Aggregate T002 evidence versions, timings, friction notes, panic-at-boundary behavior, stream ergonomics.
- Write the D3 decision into `plan_review_01.md`: chosen mechanism + explicit **escape-hatch criteria** (the conditions under which we reassess), recorded toolchain versions.
- Document the Android feasibility assumption: FRB v2 is vendor-supported on Android (cargokit path); re-validate when T022 prep runs.
- Note an invariant that de-risks the deferral: **Kotlin → Rust calls are JNI + `extern "C"` regardless of D3** (D3 governs the Dart↔Rust edge only), so the D2 headless-init constraint is not held hostage by this decision.

## Done-conditions

- [ ] D3 decision written into `plan_review_01.md` with evidence summary + escape-hatch criteria
- [ ] T022 carries the Android-spike rider (emulator stream + headless-init prototype as T022 prep)
