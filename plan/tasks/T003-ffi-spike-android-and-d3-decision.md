# T003 — FFI spike: Android emulator + headless init; record D3 decision

- **Status:** `not-started`
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** [T002](T002-ffi-spike-desktop.md) — reuses the proven bridge setup; desktop first, then port

## Goal

Prove the chosen FFI mechanism builds and runs on `android-arm64` in the emulator **and** that a pure-Kotlin foreground-service shell can initialize the Rust runtime with no Flutter engine alive. Then record the D3 decision with both spikes' evidence.

## Approach

- Build the `.so` for the Android target (FRB's cargokit or `cargo-ndk` + gradle wiring per plan §13).
- **Headless init prototype (D2 hard constraint from plan_review_01):** minimal Kotlin `Service` that starts the runtime, calls one function, and receives one event — all while no Flutter engine exists (null-intent prototype level; hardening happens in T022).
- Streaming progress from Rust → Dart in the emulator (the review doc requires both platforms as spike evidence).
- **Record the D3 decision** in `plan_review_01.md` (FRB v2 default vs manual C ABI escape hatch) considering T002 + T003 evidence. This decision gates T012 — do not start T012 before it lands.

## Done-conditions

- [ ] Bridge builds for android-arm64; streaming progress works in the emulator
- [ ] Rust runtime initializable from Kotlin with no Flutter engine (prototype)
- [ ] D3 decision written into `plan_review_01.md` with the evidence summary

