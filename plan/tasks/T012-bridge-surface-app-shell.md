# T012 — Bridge surface completion + app shell

- **Status:** `slice-2 landed 2026-12-02` — transfer-surface bridge (engine facade → FFI DTOs → Flutter Transfers tab) + **both slice-2 done-conditions live-proven** (live events render; hot-restart mid-transfer re-attach). Awaiting gate review. Deferral debt unchanged: T009 vault (slice 3), T011 resume (later), Windows build (slice 4). **Post-slice-2 follow-up DONE (`c098ce2` 2026-12-02):** enqueue surface shipped behind OS file pickers (frontend-only) — see the slice-2 block below.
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
- **Slice 2 (2026-12-02) — engine events through the bridge (needs T010) — LANDED:**
  - app-core `engine_surface.rs`: `TransferEngine` facade (process-singleton `OnceLock`), subscribe-then-snapshot attach, `enqueue_upload_file`/`enqueue_download` (facade owns large-file planning via `b2_client::plan_large_parts` — D1 preserved), pause/resume/cancel/requeue, `watch_events` sink; `EngineFacadeError` (UnknownConnection/Io/Plan).
  - bridge `transfer_surface.rs`: `get_transfer_engine()` → opaque `TransferEngineHandle`, all engine methods, `TransferEventDto`/`JobSnapshotDto` freezed surface, `ConnectionHandle::attach_to_engine`; `EngineFacadeError` → `BridgeError::Local` (pre-wire failures: no server, retry N/A).
  - Flutter: `TransfersPage` (rail tab 3), `app_state.dart` engine wiring (`attachEngine`/`applyEngineEvent` reducer — patches, never rebuilds; settled outcomes never downgraded), enqueue card + per-job cards with state chips/percent/attempt counts.
  - Gates: app-core 51 tests, bridge 12, b2-client 43+18 — all green; clippy (app-core+bridge) + fmt clean; workspace build green; `flutter analyze` 0 issues; `flutter test` 11/11; `flutter build linux --debug` green; codegen `stop_on_error` clean (u64 → BigInt everywhere incl. jobId/connectionId).
  - **Live proof (real account, 105 MiB fixture `/tmp/t012_live_upload.bin`, 2 planned parts @ recommendedPartSize 100,000,000):**
    - **Done-condition (a) — live events render:** upload fired from the UI card; job went queued → running with `0 B of 105 MiB · 0 attempts` live progress bar + Pause/Cancel controls rendering while the engine ran on an external B2 TLS connection. Frames `cap-5ac8eb1d-23..26`.
    - **Done-condition (b) — hot restart mid-transfer (desktop attach/detach):** `flutter run` hot restart (`R`, 303 ms) wiped the Dart world → UI reset to the Connection page; fresh Connect (creds prefilled via `--dart-define`) → Transfers tab pulled truth from the **still-running Rust engine**: `#1 · running · 105 MiB of 105 MiB · 2 attempts` (a real part retry ticked attempts 0→2 live). Socket telemetry across the window: `bytes_sent 49 MiB → 93 MiB → (finish)` on part host `45.11.37.186:443`; the running→done transition arrived through the NEW subscription after re-attach — `#1 · done · 105 MiB of 105 MiB · 2 attempts` (frame `cap-5ac8eb1d-28`). Subscribe-then-snapshot + watcher both survive detach/attach; transfer unaffected.
    - Run-log evidence: tmux `t012live`, `/tmp/t012_flutter_run.log`; B2 connection confirmed external throughout (`ss -tnp`).
  - **Follow-up DONE (user decision 2026-12-02) — enqueue surface shipped behind file pickers (`c098ce2`):** the manual text fields (source path / destination path / remote name) were test-only scaffold for the slice-2 live proof. Shipped form: source file via `file_selector` `openFile` (^1.1.0 — ^1.2.0 is rejected by pub), destination directory via `getDirectoryPath`, remote object name prefilled from the picked file (still editable), content type + expected SHA1 collapsed into an advanced `ExpansionTile`. Frontend-only — the picked paths cross the FFI as the same string fields the DTOs already carry (D1/layering untouched). Download destinations are full file paths in the engine (`JobSpec::Download` persists via `tokio::fs::write`), so `destinationFor` joins the picked directory with the remote base name on `Platform.pathSeparator`. Gate: `flutter analyze` 0 issues, `flutter test` 20/20 (11 prior + 9 pure-function picker tests), `flutter build linux --debug` green; commitlint passed.
- **Slice 3 — vault wiring** (needs T009/T006): connect form hands key material to the vault; persistence + degraded-mode event surfacing.
- **Slice 4 — Windows dev build** in the user's VM (phase-2 platform gate; `flutter analyze` + `flutter build windows`).

## Done-conditions (full task — slice 2/3/4 close the rest)
- [ ] DTO surface compiles for all core concepts; no internal Rust types leak (bridge review) — *slice 1 covers the data surface; engine/job DTOs stay out until slice 2*
- [ ] Windows dev build green in user's VM (`flutter analyze` + `flutter build windows`) — phase-2 gate from platform order → slice 4
- [x] Flutter app shows live engine events (states, progress) from a real transfer → **slice 2 — DONE 2026-12-02**: queued→running→done with live progress bar + attempt counter on 105 MiB 2-part multipart upload (frames `cap-5ac8eb1d-23..28`).
- [x] App killed and reopened mid-transfer: UI re-attaches and shows truth, transfer unaffected (desktop attach/detach proof) → **slice 2 — DONE 2026-12-02**: hot restart 303 ms mid-transfer; Dart world reset to Connection page; re-Connect → Transfers tab showed `running · 105 MiB · 2 attempts` from the still-running engine; transfer completed after re-attach (`done · 105 MiB of 105 MiB`), running→done event arrived on the new subscription.

