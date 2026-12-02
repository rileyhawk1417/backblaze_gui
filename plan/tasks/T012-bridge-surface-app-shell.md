# T012 — Bridge surface completion + app shell

- **Status:** `slice-1 landed 2026-12-02` — bridge data surface + shell live against the real account (`7b0f570`); awaiting gate review. Deferral debt registered: T009 vault and T010/T011 engine arrive in later slices; slice 1 ships the data surface + shell without them.
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T003](T003-ffi-spike-android-and-d3-decision.md) done; [T011](T011-durable-checkpoints-resume.md)/[T009](T009-credential-vault.md) deferred to slices by the slice plan below

## Goal

Production FFI surface (per the recorded D3 decision) and the Flutter app skeleton users will recognize: navigation shell, theme, the engine attached as a *client*.

## Approach

- Bridge: full DTO boundary (connections, objects, jobs, events, errors as codes+localized strings — taxonomy from T007), DTO-only rule enforced; explicit lifecycle for engine handles; event streams for engine state + progress.
- **Windows phase-2 gate (platform order 2026-11-23: Linux → Windows → Android):** once the DTO surface compiles on Linux, verify `flutter analyze` + `flutter build windows` in the user's VM before Android work begins. This is the dev-build leg moved from T001 (VM access: shared folder or local git remote — user decision, deferred).
- Flutter shell: scaffold/navigation (sidebar connections+buckets per plan §11 basics), light/dark themes, settings stub. Capabilities plumbing (D6) reads `AppCapabilities` through the bridge.
- The app **attaches** to a running engine; it never starts it as a dependency of itself (D2: desktop equivalent of the service host — engine process is `app-core`'s; Flutter binds when alive).

## Slices

- **Slice 1 (2026-12-02, this session) — bridge data surface + live shell:**
  - Layering per D1: `bridge → app-core → b2-client`. app-core gains the connection facade (session lifecycle, buckets, file listing, small-file up/down) with a **global tokio runtime + block_on** shape (FRB v2.13 drives plain thread-pool fns; reqwest needs the tokio reactor — official FRB/tokio pattern). Bridge owns FRB DTOs; core types never cross raw.
  - Surface slice 1a: capabilities echo (real `AppCapabilities` crossing the boundary now), `connect(keyId, appKey)` → opaque connection handle, `profile()`, `listBuckets()`, `listFiles(bucketId, ...)`, `uploadSmall`, `downloadBytes`. Typed `BridgeError` sealed enum mapped from the T007 taxonomy (B2{status,code,message,retryAfter}, Transport, InvalidResponse).
  - Numbers law (FRB friction note applied): `contentLength` stays `u64` → Dart `BigInt` — no truncation games; Dart prettify helpers handle it.
  - UI slice 1b: real shell replacing the T003 placeholder in `main.dart` — sidebar navigation (connections, buckets/files, diagnostics), material-3 light/dark toggle, connect form prefilled from `--dart-define` env vars (dev creds law, vault debt recorded in T009), live authorize + bucket list + file listing through the bridge.
  - Gate: `cargo test -p app-core` + `-p bridge`, codegen `stop_on_error`, `flutter analyze` + `flutter test` + `flutter build linux --debug`, then a live run against the real account (env creds) as the slice evidence.
  - **Slice-1 evidence (2026-12-02):**
    - Rust: app-core 3 tests, bridge 8, b2-client 61 — all green; clippy + fmt clean; workspace build green; codegen `Done!` with `stop_on_error` (BridgeError → sealed freezed class, `ConnectionHandle` opaque, `u64` → `BigInt`).
    - Dart: `flutter analyze` 0 issues; `flutter test` 5/5 (shell rail, theme cycle, per-variant taxonomy text, BigInt `prettyBytes`/timestamp);
    - **Live run** (`flutter run -d linux` + `--dart-define` prefill): authorize → account card renders real accountId/hosts + full `allowedCapabilities` chip set; bucket (name withheld here per redaction law) lists with type + id; names listing renders a real 313 B file with BigInt size + `uploadTimestamp` prettified; rail navigation + light/dark cycle manual-verified on the desktop. Zero panics in the run log.
    - Layering honored: bridge imports app-core only; b2-client stays invisible to the FFI layer (its error taxonomy travels as app-core's `ConnectionError`).
- **Slice 2 — engine events through the bridge** (needs T010): event streams for job state + progress (sink-param shape proven in T002), attach/detach lifecycle, the two remaining done-conditions below.
- **Slice 3 — vault wiring** (needs T009/T006): connect form hands key material to the vault; persistence + degraded-mode event surfacing.
- **Slice 4 — Windows dev build** in the user's VM (phase-2 platform gate; `flutter analyze` + `flutter build windows`).

## Done-conditions (full task — slice 2/3/4 close the rest)
- [ ] DTO surface compiles for all core concepts; no internal Rust types leak (bridge review) — *slice 1 covers the data surface; engine/job DTOs stay out until slice 2*
- [ ] Windows dev build green in user's VM (`flutter analyze` + `flutter build windows`) — phase-2 gate from platform order → slice 4
- [ ] Flutter app shows live engine events (states, progress) from a real transfer → slice 2
- [ ] App killed and reopened mid-transfer: UI re-attaches and shows truth, transfer unaffected (desktop attach/detach proof) → slice 2

