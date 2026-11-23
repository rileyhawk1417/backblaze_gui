# T012 — Bridge surface completion + app shell

- **Status:** `not-started`
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T003](T003-ffi-spike-android-and-d3-decision.md), [T011](T011-durable-checkpoints-resume.md), [T009](T009-credential-vault.md) — D3 locked, engine+resume real, vault wired

## Goal

Production FFI surface (per the recorded D3 decision) and the Flutter app skeleton users will recognize: navigation shell, theme, the engine attached as a *client*.

## Approach

- Bridge: full DTO boundary (connections, objects, jobs, events, errors as codes+localized strings — taxonomy from T007), DTO-only rule enforced; explicit lifecycle for engine handles; event streams for engine state + progress.
- **Windows phase-2 gate (platform order 2026-11-23: Linux → Windows → Android):** once the DTO surface compiles on Linux, verify `flutter analyze` + `flutter build windows` in the user's VM before Android work begins. This is the dev-build leg moved from T001 (VM access: shared folder or local git remote — user decision, deferred).
- Flutter shell: scaffold/navigation (sidebar connections+buckets per plan §11 basics), light/dark themes, settings stub. Capabilities plumbing (D6) reads `AppCapabilities` through the bridge.
- The app **attaches** to a running engine; it never starts it as a dependency of itself (D2: desktop equivalent of the service host — engine process is `app-core`'s; Flutter binds when alive).

## Done-conditions

- [ ] DTO surface compiles for all core concepts; no internal Rust types leak (bridge review)
- [ ] Windows dev build green in user's VM (`flutter analyze` + `flutter build windows`) — phase-2 gate from platform order
- [ ] Flutter app shows live engine events (states, progress) from a real transfer
- [ ] App killed and reopened mid-transfer: UI re-attaches and shows truth, transfer unaffected (desktop attach/detach proof)

