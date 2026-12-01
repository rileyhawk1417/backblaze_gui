# T003 — D3 decision: FFI mechanism (desktop evidence; Android spike deferred)

- **Status:** `done` **2026-11-29** — D3 = FRB v2 locked (commit `291584d`); escape-hatch criteria recorded in plan_review_01 §D3
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** [T002](T002-ffi-spike-desktop.md) — aggregates T002's evidence into the decision

## Result

**D3 = FRB v2, locked** — written into `plan_review_01.md` §D3 ([commit on main](../../docs/plan_review_01.md)):

- Decision paragraph with rationale drawn from the T002 evidence (six crossings live, panic containment with backtraces, cargokit built the Linux bundle end-to-end).
- **Version pinning law:** codegen 2.13.0 == `flutter_rust_bridge = "=2.13.0"` == pubspec `2.13.0`; codegen repo-local at `.tools/bin/` (global v1.80.1 belongs to another project).
- **Escape-hatch criteria** (per-crossing or whole bridge → manual JSON C ABI, behind the same DTO contract): build-chain failure on a target after one bounded attempt (T022 prep = Android's first attempt); persistent FRB runtime defect past one deliberate fix; traced product constraint (startup/size) that a thinner ABI demonstrably meets.
- **Invariant:** Kotlin → Rust is JNI + `extern "C"` regardless of D3; Android assumption (vendor cargokit path) re-validated at T022 prep.
- Decision-log row (plan_review_01) and index D-table/Open-questions updated to Decided/RESOLVED.

## Approach

- Aggregate T002 evidence versions, timings, friction notes, panic-at-boundary behavior, stream ergonomics.
- Write the D3 decision into `plan_review_01.md`: chosen mechanism + explicit **escape-hatch criteria** (the conditions under which we reassess), recorded toolchain versions.
- Document the Android feasibility assumption: FRB v2 is vendor-supported on Android (cargokit path); re-validate when T022 prep runs.
- Note an invariant that de-risks the deferral: **Kotlin → Rust calls are JNI + `extern "C"` regardless of D3** (D3 governs the Dart↔Rust edge only), so the D2 headless-init constraint is not held hostage by this decision.

## Done-conditions

- [x] D3 decision written into `plan_review_01.md` with evidence summary + escape-hatch criteria
- [x] T022 carries the Android-spike rider (emulator stream + headless-init prototype as T022 prep) — rider was written into T022 during the platform-order restructure; verified present in the same session
