# T022 — Android service host + D2.a runtime requirements

- **Status:** `not-started`
- **Milestone:** M5 ([index.md](../index.md))
- **Depends on:** [T003](T003-ffi-spike-android-and-d3-decision.md), [T011](T011-durable-checkpoints-resume.md), [T012](T012-bridge-surface-app-shell.md) — Android FFI proven, engine + bridge real

## Goal

The Kotlin foreground service that hosts the Rust runtime on Android — implementing the **entire D2.a do-not-lose list** (plan_review_01) so the Android phase never rediscovers them (the reason that list exists: "we are not in the dark").

## Approach — D2.a checklist, each item an explicit sub-deliverable

- **T022 prep rider (deferred T003 Android spike, platform order 2026-11-23):** before writing the full service — build the bridge `.so` for `android-arm64` and run it in the emulator; prototype headless init from Kotlin (start runtime, one call, one event, no Flutter engine), re-validating the D3 decision for Android (FRB cargokit path or cargo-ndk per plan §13). D2.a items come after.
- **[ ] Panic containment (item 1):** panics caught at the FFI boundary (spike-proven in T002) + global panic hook → logcat; service survives a runtime panic.
- **[ ] Supervisor/restart (item 2):** service detects dead/wedged runtime, re-initializes it without restarting the app process.
- **[ ] Resume survives the panic (item 3):** T011's persistence discipline re-verified under panic on-device (same invariant, second kill model).
- **[ ] Null-intent engine start (item 4):** service re-created by Android (`START_STICKY`, null intent — Syncthing's condition-driven property from research_01 §1.5) brings the runtime up with no carried payload.
- **[ ] Orphan cleanup at start (item 5):** before use, reconcile any previous instance's mid-write state (in-process makes this cheap — research_01 §5).
- **[ ] Battery-optimization exemption UX (item 6):** first-run request; **loud degradation** if revoked — never silent stalls.
- **[ ] FGS types, Android 14+ (item 7):** correct `foregroundServiceType` (dataSync-family trade-offs documented); UIDT jobs noted as future addition, not replacement.
- FGS lifecycle: correct start/stop, persistent notification with progress (plan §10), service owned by app — UI binds as a client only.

## Done-conditions

- [ ] All seven D2.a items demonstrably green on a device/emulator runbook (recorded in the task file)
- [ ] Engine runs from the service with the Flutter activity fully closed; transfers continue
- [ ] Runtime restart after forced stop resumes an in-flight transfer (item 3 evidence)

