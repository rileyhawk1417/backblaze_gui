# T022 — Android service host + D2.a runtime requirements

- **Status:** `prep-rider-POC-done` → `s1-landed` (main build underway)
- **Milestone:** M5 ([index.md](../index.md))
- **Depends on:** [T003](T003-ffi-spike-android-and-d3-decision.md), [T011](T011-durable-checkpoints-resume.md), [T012](T012-bridge-surface-app-shell.md) — Android FFI proven, engine + bridge real

## Goal

The Kotlin foreground service that hosts the Rust runtime on Android — implementing the **entire D2.a do-not-lose list** (plan_review_01) so the Android phase never rediscovers them (the reason that list exists: "we are not in the dark").

## Approach — D2.a checklist, each item an explicit sub-deliverable

- **T022 prep rider (deferred T003 Android spike, platform order 2026-11-23):** before writing the full service — build the bridge `.so` for `android-arm64` and run it in the emulator; prototype headless init from Kotlin (start runtime, one call, one event, no Flutter engine), re-validating the D3 decision for Android (FRB cargokit path or cargo-ndk per plan §13). D2.a items come after.
  - **DONE 2026-12-08 night, all four checks green** (night 2026-12-08→09, receipts `plan/night-20261208.md`):
    1. **POC-a `.so` build:** cargo-ndk (NDK `28.2.13676358`, `--platform 24`) → `libbridge.so` for `aarch64-linux-android` in one bounded attempt — no keyring/zbus wall, `aws-lc-rs`+`rustls`+`reqwest`+`rusqlite bundled` all compile clean for android. x86_64 sibling built for the emulator vehicle (only x86_64 system-images provisioned — documented deviation; arm64 artifact archived `var/run/20261208/t022-poc/so/`).
    2. **POC-b cargokit-vs-cargo-ndk:** **cargokit works out of the box** — `flutter build apk --debug` built bridge for all three android ABIs (aarch64/x86_64/i686) automatically with zero gradle wiring. cargo-ndk proven as the manual fallback (both routes produce a loadable `libbridge.so`). jniLibs prebuild artifacts removed from the tree afterwards (double-build guard for T022 main: pick cargokit, don't leave jniLibs coexisting).
    3. **POC-c emulator boot:** AVD `b2ui-prep-35` (image `android-36;google_apis;x86_64` — provisioning's cmdline-tools only validates that package path), own port 5584, ANDROID_SERIAL law honored. Real app debug APK installed + booted; screenshot receipt `var/run/20261208/t022-poc/poc-boot-1.png` shows full UI + **typed FFI error rendered**: `BridgeError.local(app database: neither XDG_DATA_HOME nor HOME is set — no place for app data)` = RustLib init + boot bridge call round-tripped (loud, honest). **T022-main work item found:** android data-dir seam (filesDir via platform channel → db parent) before any device-real usage.
    4. **POC-d headless, no Flutter engine:** new permanent seam **crossing 7** in `crates/bridge/src/api/boundary_lab.rs` (`boundary_lab_headless_json` + `_free`, plain `#[no_mangle] extern "C"`, JSON in/out, never panics — FRB wire fns are not standalone-callable). NDK-clang C caller `poc_headless.c` on-device via dlopen/dlsym: `CALL1 {ok:true,echo:{hello-headless,n:7}}`, `CALL2 {ok:false,error:…}` (garbage → typed error, process alive), `VERDICT: HEADLESS-CROSSING-OK EXIT=0`. Kotlin JNI shim = formality for T022 main; rust→dart **streams** headless stay open (need the dart isolate) — noted, not silently dropped.
- **[x] s1 — android data-dir seam (filesDir → db parent)** — LANDED 2026-12-09 evening, commit `162f5e0`, on-device receipt `var/run/20261209/t022-s1/`:
  - `app_dirs::set_app_data_root` (set once at boot; same-path idempotent for hot restarts; a conflicting second root is loud — two roots would silently split user data). `app_data_dir` serves the override ahead of the XDG/HOME derivation; desktop keeps its exact behavior (override unset).
  - Bridge: `set_data_root(dir)` validates an absolute path; FRB regen ships `setDataRoot` (codegen ran clean alongside the S3 thread's WIP — generated diffs carry only `setDataRoot`).
  - Dart boot: `main()` calls `setDataRoot(files-dir)` on Android only, AFTER `RustLib.init()`, BEFORE any AppState boot call — ordering is the whole guarantee. Failure prints + rethrows (loud, never silent.
  - **On-device proof (AVD `b2ui-prep-35`, emulator-5584):** app boots to the connection page with NO db error (POC's loud "neither XDG_DATA_HOME nor HOME is set" gone); `run-as dev.seanriley.backblaze_gui ls files/backblaze-gui/` shows `app.db` + `-wal` (82 KiB — migrations actually ran) + `-shm`, owned by the app uid. Receipts `seam-boot-1.png` (first boot incl. an emulator-side SystemUI ANR on swiftshader — NOT the app), `seam-boot-2-clean.png`.
- **[x] s2 — panic containment (item 1)** — LANDED 2026-12-09 night, commit `1c77772`, on-device receipt `var/run/20261209/t022-s2-logcat.txt` + `lab-run2.png`:
  - `install_panic_hook()` (bridge `app_surface`): OnceLock-idempotent; chains the platform default behind a greppable `[rust-panic]` marker — `__android_log_print` (tag `b2bridge`) on Android (stdout of an app process is discarded unless the stdio redirect is on; the log ring buffer is not), `eprintln` elsewhere. Payload interior NULs replaced before the CString (a hook that panics aborts the process — never).
  - Dart boot: `installPanicHook()` immediately after `RustLib.init()`, before `setDataRoot` — boot ordering must not depend on which surface installs first.
  - **On-device proof (emulator-5584):** diagnostics → boundary lab → all six probes PASS, incl. `boundary-panic`; logcat shows `E b2bridge: [rust-panic] panicked at crates/bridge/src/api/boundary_lab.rs:120:5: / lab: deliberate boundary panic` and the follow-up call still works (probe 6 ran after). Desktop-compile of the android cfg path validated first via `cargo-ndk … check --target x86_64-linux-android` (found + fixed the API-name error before gradle; plain cargo check can't compile android build-scripts — build-scripts need the NDK env).
- **[x] s3 — foreground-service skeleton** — LANDED 2026-12-09 night, commit `ed05e82`, receipts `var/run/20261209/t022-s3/`:
  - `RuntimeService.kt`: FGS with the `dataSync` type (34+ explicit `startForeground` 3-arg), persistent notification (channel `transfer_engine`, id 42), `START_STICKY`; the null-intent `onStartCommand` branch logs the sticky-recreation seam (items 4/5 reconcile hooks land where the engine actually lives below this service).
  - `MainActivity.kt` hosts the `dev.seanriley.backblaze_gui/runtime` MethodChannel (`startRuntimeService`); Dart boot calls it after the data-root seam; `WidgetsFlutterBinding.ensureInitialized()` required before the channel (first run failed loud with `Binding has not yet been initialized` — the binding law).
  - Manifest: `FOREGROUND_SERVICE` + `FOREGROUND_SERVICE_DATA_SYNC` + `POST_NOTIFICATIONS` declared; service non-exported.
  - **On-device proof (emulator-5584):** `dumpsys activity services` → `ServiceRecord … isForeground=true foregroundId=42 types=0x00000001` (dataSync); logcat `I b2runtime: service created → foreground entered`. **Finding (honest):** the shade does NOT show the notification — POST_NOTIFICATIONS is runtime-denied for a fresh debug install; the FGS still runs. The first-run request + loud degradation is item 6's deliverable. Receipts `dumpsys-service.txt`, `logcat-service.txt`, `notification.png` (suppressed shade included as evidence).
- **[x] s4 — notification permission at boot (item 6, notification half)** — LANDED 2026-12-09 night, commit `03d3241`, receipts `var/run/20261209/t022-s4/`:
  - `ensureNotificationPermission` on the `runtime` MethodChannel: on 33+ boots without the grant, `requestPermissions` fires (re-denied asks deep-link to settings — no nag loop); grant result logged via `b2runtime`; Dart boot calls it before starting the service.
  - **On-device chain proof:** request dialog at boot (`perm-dialog.png`) → `grant result: granted` (`logcat-perm.txt`) → fresh boot shows `backblaze_gui — Transfer engine running` in the shade's silent section (`notification-final.png`; importance-low by design). **Battery-optimization half of item 6 stays open** (special-permission intent + loud degradation UI — next window).
- **[ ] Supervisor/restart (item 2):** service detects dead/wedged runtime, re-initializes it without restarting the app process.
- **[ ] Resume survives the panic (item 3):** T011's persistence discipline re-verified under panic on-device (same invariant, second kill model).
- **[ ] Null-intent engine start (item 4):** service re-created by Android (`START_STICKY`, null intent — Syncthing's condition-driven property from research_01 §1.5) brings the runtime up with no carried payload.
- **[ ] Orphan cleanup at start (item 5):** before use, reconcile any previous instance's mid-write state (in-process makes this cheap — research_01 §5).
- **[ ] Battery-optimization exemption UX (item 6):** first-run request; **loud degradation** if revoked — never silent stalls.
- **[ ] FGS types, Android 14+ (item 7):** correct `foregroundServiceType` (dataSync-family trade-offs documented); UIDT jobs noted as future addition, not replacement.
- FGS lifecycle: correct start/stop, persistent notification with progress (plan §10), service owned by app — UI binds as a client only.

## Done-conditions

- [x] **Prep rider POC complete** (2026-12-08 night): four checks + receipts recorded; Android platform de-risked — both build routes proven, headless crossing proven, android data-dir seam identified for the service work below
- [ ] All seven D2.a items demonstrably green on a device/emulator runbook (recorded in the task file)
- [ ] Engine runs from the service with the Flutter activity fully closed; transfers continue
- [ ] Runtime restart after forced stop resumes an in-flight transfer (item 3 evidence)

