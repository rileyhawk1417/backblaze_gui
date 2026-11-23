# Research 01 — How Syncthing-Android hosts its core (and what we adopt)

Status: research note (2026-11-23)
Feeds: `plan_review_01.md` D2 — transfer engine hosting model ("core as a service")
Question investigated: how does the Syncthing Android wrapper handle the handoff between the "UI app" and the "service hosting the core" — who initializes, who attaches, what happens on process death.

Primary sources verified directly from the official wrapper source (`syncthing/syncthing-android`, branch `main` — now archived/discontinued, see §4), plus the maintained fork wiki and related projects.

---

## 1. The definitive model (six points)

1. **The core is a separate native child process, not a library call.** The Go daemon is compiled per-ABI as `libsyncthing.so` and packaged inside the APK. `SyncthingRunnable.java` chmods it executable and launches it with `ProcessBuilder` — a real fork of a child process owned by the app.
2. **A foreground service owns the core's life cycle.** `SyncthingService.java` runs as a foreground service with a persistent notification. The UI never owns the core; the service does. The core runs even when no UI is open — gated only by run conditions.
3. **Life cycle is driven by conditions, not by intents from the UI.** A `RunConditionMonitor` (network, power, battery-optimization, schedule) decides "shouldRun". Start/stop of the binary is the service's reaction to that decision. The UI can open and close all day; it does not start or stop the core.
4. **The UI is a thin client over an internal API.** Activities bind to the service (Binder), receive its state machine through listeners, and consume data via REST over localhost (`127.0.0.1:8384`) + an event stream (`EventProcessor` over `/rest/events`). All progress/connection info flows as events; no UI polling of in-memory state.
5. **Process death is assumed, not prevented.** Android killing the app process kills the child daemon too (documented in issue #781: "Android kills the syncthing process when activity is closed… It gets automatically restarted by SyncthingService, but syncing gets interrupted"). Recovery on process death: `START_STICKY` — Android recreates the service and calls `onStartCommand` with a **null intent**; the wrapper checks this case *after* reconstructing its `RunConditionMonitor`, so the monitor re-evaluates conditions and starts the core again. Sticky restart therefore works **because conditions drive the start, not because the intent carried the request**.
6. **Resume fidelity comes from the engine's own persisted state, not the wrapper.** The Android wrapper carries no transfer state. Interrupted syncs resume because the Syncthing core itself persists block-level state and an index DB on disk. The wrapper's job on restart is only to bring the core back up.

## 2. Mechanics worth stealing (verified details)

**Service state machine** (`SyncthingService.State`): `DISABLED → INIT → STARTING → ACTIVE`, plus `ERROR`. States are broadcast to bound listeners; the notification content follows the state. Clean, explicit, and testable — we mirror this for our engine (e.g., `IDLE → STARTING → RUNNING`, `STOPPING`, `ERROR`).

**Startup sequence inside the service** (each step has a failure path):

1. `ConfigXml` — create/migrate core config (`StartupTask`, async).
2. Spawn the binary runner on its own thread (`SyncthingRunnable` on `mSyncthingRunnableThread`).
3. `PollWebGuiAvailableTask` — poll the local REST/WebGUI endpoint until the core is actually alive; only then proceed.
4. `RestApi.readConfigFromRestApi()` — pull live config from the core.
5. State → `ACTIVE`; `EventProcessor` starts consuming the event stream.

**Exit-code protocol of the child** (`SyncthingRunnable.run()` on `process.waitFor()`):

- `0` / `137` (SIGKILL): intentional shutdown — stay quiet.
- `1`: "another instance already running" → send `ACTION_RESTART` to the service.
- `3`: "restart requested via REST" → send `ACTION_RESTART`.
- anything else: crash → notification.

**Orphan cleanup is a first-class startup step.** Before starting, the service always runs a defensive `shutdown()` first — with the comment: *"HACK: make sure there is no syncthing binary left running from an improper shutdown (eg Play Store update)"*. Orphaned cores are treated as a routine failure mode, not an edge case.

**Stop-during-startup race handled explicitly.** `onDestroy()` during `STARTING` defers actual core shutdown until initialization completes (`mDestroyScheduled`). The wrapper acknowledges that users/system can request stop while the core is mid-startup.

**Kill hygiene:** `killSyncthing()` finds PIDs via `ps`, sends `SIGINT`, waits, then `SIGKILL` as fallback.

**Battery / Doze:** the maintainer fork wiki states plainly that a **battery-optimization exemption is effectively mandatory** — the first-run wizard asks for it; "the app will cease to function if the permission is revoked". A partial wake lock exists but is an opt-in setting (treated as a workaround, not a guarantee).

## 3. Answers to the handoff question, directly

| Question | Syncthing's answer |
|---|---|
| Who initializes the core? | The foreground service, on its own — driven by run conditions, never by an intent from the UI |
| Who attaches to a running core? | Any UI: binds via Binder → subscribes to state + run-condition listeners → consumes REST/events on localhost |
| What happens when the UI dies? | Nothing to the core. It keeps running. UIs are disposable consumers |
| What happens when the process dies? | Core dies too (unavoidable). Service re-created (`START_STICKY`, null-intent path), conditions re-evaluated, core restarted; work resumes from the core's own persisted state |
| What happens when the core crashes? | Exit-code loop notices → `ACTION_RESTART` → service restarts the child; the UI learns via the state change, not via dying with it |

## 4. Project status context (surprising and relevant)

- **The official Android app is discontinued** — README carries a "Discontinued" notice: last release with the December 2024 Syncthing version, then archived. Stated reason: *"a combination of Google making Play publishing something between hard and impossible and no active maintenance"*.
- Life continues in the maintained fork (**Syncthing-Fork / `researchxxl/syncthing-android`**, Catfriend1) — same architecture, active wiki (battery doc updated Nov 2025).
- A modern third implementation (**SyncUp**, 2025, React Native, iOS+Android from one codebase) chose the **in-process** route: daemon embedded via `gomobile`, "no subprocess, no IPC". The 2017 gomobile PR (#959) in the official repo shows in-process was always an option they evaluated and moved away from.
  - Note: Syncthing's move away from in-process was partly historical (DNS hacks, crash isolation of a Go runtime inside an app process). This is the same trade-off we face with an in-process Rust runtime: simpler wiring (FRB) vs crash-domain coupling. Neither is wrong — but crash coupling means our engine's durability discipline (D2 invariant) is not optional.

## 5. What we adopt / what we do differently

**Adopt (goes into the Phase 0/5 Kotlin service design):**

- Foreground service owns the core; run conditions (simplified for us: charging/network/user setting) can start/stop the engine.
- Explicit state machine broadcast to UI as events (our FFI event stream replaces REST).
- Poll-until-core-alive as a distinct startup phase, with a defined timeout and error path.
- Defensive orphan cleanup before every start — an engine instance must assume a previous one may have died mid-write.
- `START_STICKY` + **null-intent-safe restart**: the service must be able to bring the engine up on a re-created instance without any intent payload. (Syncthing only achieves this because its start is condition-driven — we copy that property deliberately; do not let the engine start depend on intent extras.)
- Exit-code/restart loop for the core, if we ever run it as a child process instead of in-process.

**Do differently:**

- **In-process Rust runtime via FFI** (our D3 path), not a separate child process. Consequence: crash coupling — a Rust panic takes the service process down. Mitigations to design into the spike: panic hooks + a supervisor thread that can restart the runtime instance, and durable checkpoint state so a restarted runtime resumes (this is exactly the Syncthing lesson: resume lives in the engine's persisted state, not in the process).
- **UIDT (Android 14+ user-initiated data transfer jobs)**: Syncthing never adopted these (the architecture predates them). Our plan keeps FGS as the base (now validated by precedent) and treats UIDT as an *addition* to investigate in Phase 5, not a replacement.
- **Distribution:** the official app's death is a concrete precedent for the plan's packaging/update-strategy risk — Play policy friction is a project-killing variable. For our use case, direct-APK distribution is a legitimate first-class option, not a fallback.

**Open follow-ups for Phase 5 (parked):**

- Read the fork's current service code for Android 14 FGS-type declarations and their newer handling.
- Check whether any project has wired UIDT jobs to a native engine (no known example yet — spike territory).

## Sources

- `syncthing/syncthing-android` `SyncthingRunnable.java` (official, main branch) — exec mechanics, exit-code protocol, kill paths
- `syncthing/syncthing-android` `SyncthingService.java` (official, main branch) — state machine, START_STICKY/null-intent path, run-condition wiring, orphan-cleanup comment, deferred destroy
- Official repo README — discontinuation notice (Dec 2024), Play-publishing reason
- `researchxxl/syncthing-android` wiki — "Info on battery optimization and settings affecting battery usage" (updated 2025-11): doze exemption effectively mandatory
- `syncthing/syncthing-android` issue #781 — Android kills the daemon process; auto-restart by service; interruption of syncing
- PR #959 ("Build with Gomobile", 2017–2018) — history of the in-process alternative
- `siddarthkay/syncup` README — modern in-process `gomobile` implementation (React Native, 2025)
