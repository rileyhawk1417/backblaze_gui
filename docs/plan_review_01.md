# Plan Review 01 — Open Points from the Architecture Discussion

Status: review record (round 1, 2026-11-23; round-2 addenda marked "agreed in round 2" / "round-2 update") — **all decisions below were folded into `over_view_plan.md` on 2026-11-29 (T005, folds E1–E15)**; this doc is now the historical record of positions and reasoning per its own strike protocol. Still open after the fold: D4 per-connection-vs-master secret (settles at Phase 1 credentials work), Windows code signing (optional), Linux packaging choice, and the §16 Flutter-FFI-stability risk (largely answered by T002; formally re-checked at T022 prep, Android leg).
Companion to: `over_view_plan.md` — this file captures review round 1: positions taken in discussion, open decisions, and items the plan must absorb. Nothing here is binding until marked Resolved in the decision log. Resolved items should be folded back into `over_view_plan.md` and struck from here.

---

## D1 — Native-only thin client; drop AWS SDK for Rust

**Direction (agreed):** Drop AWS SDK for Rust as a default dependency. The B2 Native API surface the app actually needs is small (roughly 12–18 calls) and a thin in-house client is realistic. If we own the native client, it covers everything the app requires — listing, upload/download, copy, delete, versions, hide, keys, buckets — and **the S3 layer collapses from "second provider" to "optional future provider"** kept only behind the abstraction boundary from §6 of the plan.

**Trade-offs we accept (must be conscious):**

- We lose standard-tooling interop as a *first-class* path. Mitigation: keep aws-cli / rclone as an **external verification oracle** during development (they still speak S3 to the same bucket; catches checksum/encoding bugs cheaply).
- Native auth tokens expire (re-auth loop in the client is mandatory, not optional).
- Uploads require checksums (SHA1 / CRC32c; per-part on large files) — checksum computation belongs inside the transfer layer by design.
- Private-bucket direct downloads need `b2_get_download_authorization` tokens.
- B2 rate limits (429/503 + Retry-After) must be honored by the retry policy.

**Fork an existing crate or write from scratch?**

Ecosystem state (crates.io API, checked 2026-11-23):

| Crate | Last updated | Read |
|---|---|---|
| `backblaze-b2` (Darksonn) | 2017 | Pre-async era, abandoned |
| `b2-client` (rjframe) | 2022 | HTTP-client-agnostic design, 0.1.3, stale |
| `b2_backblaze` | 2025-05 | Async but small-file uploads only |
| `backblaze-b2-client` (SalahaldinBilal) | **2026-10** | Freshest: Tokio, auto re-auth, full B2 request mapping via simple client — but WIP 0.x, high-level path covers uploads only, ~124 recent downloads |
| `btwo` | 2025-09 | 0.1.0, inactive |

**Conclusion:** no crate is a foundation. Even the freshest is a young 0.x with a tiny user base, and forking means adopting someone's type system, transport stack, and half-finished abstractions before we've shaped our own provider trait — the update-to-current-API work roughly equals a rewrite anyway.

**Recommendation:** write from scratch against the official B2 Native API docs, but *mine* the existing crates for gotchas (re-auth loop, upload-URL life cycle, retry strategy, checksum corner cases) — `backblaze-b2-client` is the most useful read. This decision is revisited only if the from-scratch estimate blows past roughly 2–3k LOC.

**Testing approach — capture once, then mocked (agreed in round 2):** continuous live testing is *not* the default.

1. **One-time live validation campaign** against a real test bucket, working through the verification checklist below end-to-end; findings recorded here.
2. **Behavior contract + fixtures:** the real request/response pairs captured during the campaign become recorded fixtures — including error paths (token expiry mid-transfer, `429 Retry-After`, partial upload failure).
3. **Routine CI runs fully mocked** against the fixtures: fast, deterministic, no credentials in CI.
4. **Opt-in live smoke suite** (env-gated, run manually at milestones / before releases): the thin oracle that keeps mocks honest.
5. **Contract law:** if the live suite and the mocks ever disagree, that is a real bug — fix the mock or the client, then re-record. The captured behavior contract is the source of truth; mocks are its projection, never the reverse.

The known failure mode of "live once, mock forever" is **drift**, in two forms — with different defenses (revised after round-2 discussion, where the user's point was "that's what API versioning is for and locking it"):

1. **Live API evolution.** Covered almost entirely by versioning + pinning: B2's Native API is stable and versioned, breakage is rare, and every fixture records its capture date so the contract pins the behavior we observed. The live suite is only a backstop here.
2. **A wrong assumption fossilized in the fixtures on day one.** Versioning *cannot* catch this: the API never changes, so nothing ever signals the error — every mock-based test keeps passing against a lie. This — not API evolution — is what the opt-in live suite (step 4) exists for.

And keeping step 4 honest: **fixtures are locked** — modification only by deliberate re-record with a stated reason.

aws-cli/rclone against the same bucket via an S3 key remains the independent cross-check oracle.

**Embed in workspace or give it its own repo?**

**Recommendation:** own crate **inside the workspace** first, with hard dependency hygiene: no app crates, no app types in its public API — pure client + auth/session state.

**Acknowledged up front: this crate will become its own thing at some point (agreed in round 2).** The extraction is not a maybe — the trigger below makes it scheduled-by-condition. The hygiene rules exist for exactly that moment: no app-crate dependencies, no app types in the public API, no references to app concepts (editions, capabilities) mean that when the trigger fires, moving out is a chore (`.gitignore` move + repo + `Cargo.toml`), not a project.

Reasons for not extracting early:

- The client's API will churn fastest during Phase 1–2, shaped by what the app learns. A separate repo adds CI, semver ceremony, and dependency-pinning churn for zero early benefit.
- Extraction is cheap *if* the crate is dependency-clean: `git mv` to a repo + `cargo publish` later.

**Extraction trigger (write it down now):** extract to its own repo when (a) the API surface is stable across a milestone, or (b) a second consumer exists (CLI, scripts). Not before.

**Phase 0/1 verification checklist against a live B2 account** (feeds plan §16):

- [ ] Required checksum policy: when SHA1 vs CRC32c, per-part requirements on large files
- [ ] `recommendedPartSize` / `absoluteMinimumPartSize` semantics for our account tier; part-count caps
- [ ] Auth token lifetime + re-auth behavior mid-transfer
- [ ] Upload URL / part upload URL life cycle and re-acquire on failure
- [ ] 429/503 + Retry-After handling across concurrent requests
- [ ] Unicode key normalization rules (B2 accepts what exactly? NFC/NFD pitfalls on Linux/macOS)
- [ ] Private-bucket download authorization tokens (scope, expiry)
- [ ] `b2_delete_file_version` vs hide-marker behavior for the UI delete contract (D5)
- [ ] `b2_get_account_info` fields for quota/usage display
- [ ] Copy (`b2_copy_file` / `b2_copy_part`) constraints (min file size, same-bucket limitations)

---

## D2 — Transfer engine process model ("independent of the GUI" made mechanical)

The plan's requirement "the transfer engine must not depend on the Flutter application remaining active" — and discussion's framework-agnostic corollary: **this problem exists no matter which UI framework we pick.** The invariant should be reformulated as:

> The engine must be *hostable while no UI engine is alive*, and every transfer must be *resumable after full process death*.

**Prior art — Syncthing.** Worth studying deliberately (project + its Android wrapper):

- Core daemon (Go) is a long-lived "core as a service" with an API surface; GUI is a thin client (on desktop a web UI, on Android native UI). Mirrors our Rust-core/Flutter split exactly.
- On Android the daemon is hosted inside a foreground service; the app process can still be killed — work stops. Correctness comes from **persisted state + resume**, never from surviving kills.
- Lesson: define the engine's life cycle as start/pin/stop *independent of any UI*. Flutter is one client of the engine, not its host.

**Round-2 update: investigated in depth — see `research_01_syncthing_android_hosting.md`.** Verified from the wrapper's actual source: the core runs as a separate native child process exec'd from the APK; a foreground service owns its life cycle (explicit state machine + START_STICKY + a run-condition monitor that decides start/stop); the UI merely binds and consumes REST over localhost + an event stream; process-death recovery works because the service re-creates itself and the conditions re-evaluate — not because of anything the UI does.

Take-aways folded into the spike criteria below: (a) the service must be able to start the headless runtime on a re-created instance with a null intent (condition-driven, no payload carried across death); (b) resume lives in the engine's persisted state, never in a UI session; (c) start with a defensive orphan-cleanup (engine must assume a previous instance died mid-write); (d) we go in-process via FFI (not Syncthing's child-process model), so panic/supervision handling is a new requirement the spike must answer.

### D2.a — Android hosting requirements (do-not-lose list, written for when we build the Android version)

Recorded explicitly at the user's request so Android-phase work doesn't rediscover these from scratch. Syncthing's subprocess model gave it crash isolation for free; our in-process FFI runtime deliberately gives that up, so:

- [ ] **Panic containment:** a Rust panic must not silently take the foreground service down. Panics are caught at the FFI boundary and converted to error events/codes; a global panic hook logs through logcat.
- [ ] **Supervisor/restart:** the Kotlin service can detect a dead or wedged runtime and re-initialize it — without restarting the whole app process.
- [ ] **Resume survives the panic** (the key one): all checkpoint state (transfer progress, part offsets, tokens) is persisted *before* an operation starts and updated incrementally — so a runtime restarted after a panic resumes exactly the way a process restarted after death does. Same durable-state invariant, verified under two kill models.
- [ ] **Null-intent engine start:** the service brings the runtime up on a re-created instance with no intent payload (Syncthing's condition-driven property, copied on purpose).
- [ ] **Orphan cleanup at start:** assume a previous runtime instance died mid-write; recover/clean before use (Syncthing does this defensively before every launch — in-process makes it cheaper, not optional).
- [ ] **Battery-optimization exemption UX:** treat it as effectively required (per the maintained Syncthing fork's wiki); first-run flow asks for it; if revoked, the app must degrade loudly, not silently.
- [ ] **Android 14+ foreground service types:** declare correct FGS types for the transfer work; investigate UIDT (user-initiated data transfer) jobs as an *addition*, not a replacement — Syncthing predates UIDT and never adopted it.

Items 1–3 (panic containment, supervisor, resume-under-panic) must be answered in the Phase 0 spike; the rest land as acceptance criteria when the Android phase is designed.

**Hard constraint this imposes on the FFI layer (D3):** the Rust runtime must be initializable from Kotlin (foreground service) without a live Flutter engine; UI reads progress only when attached. This reshapes how the plan builds the bridge and must be validated in the Phase 0 spike.

**Spike acceptance criteria (add to plan Phase 0):** a 1 GB upload survives: app backgrounded → OS freeze → process killed *with the foreground service alive*, then resume completes; and the same transfer state recovers after total process death on next launch.

---

## D3 — FFI bridge: what "FRB" means and the recommendation

**Term:** FRB = `flutter_rust_bridge`, a code-generation tool that binds Rust to Dart. You write plain Rust functions and DTO structs; the generator emits Dart bindings, the serialization layer, and a runtime that wires them over FFI. Key capabilities for us:

- Rust `async fn` → Dart `Future` (Tokio-integrated), so core calls are awaitable from Dart without callback plumbing.
- Rust streams → Dart streams: transfer progress (`0.42%… 0.47%…`) and engine events arrive as Dart streams with no hand-written codec.
- Ships loader/build glue including Android (gradle/cargokit), i.e., the platform-target plumbing the plan's §13 flags as its own task.
- DTO-only discipline still applies: we never expose internal Rust types; we define deliberate bridge types.

**What it costs:** a codegen build step, extra dependencies in the bridge crate, opinionated crate layout, occasional version churn between FRB releases.

**Option B (manual C ABI):** small `extern "C"` surface taking/returning serialized payloads (JSON strings via serde are the pragmatic encoding), plus Flutter event channels for progress/events. Full control, tiny dependency footprint, very debuggable (the wire format is human-readable). Costs: hand-write all serialization, error paths, stream wiring, and library loading per platform — significant glue work given our API surface (listings, progress, events, multi-connection state).

**Recommendation:** FRB v2 as the default choice, manual JSON-C-ABI as escape hatch if FRB's build chain fights a target. The boundary *contract* (DTOs only, explicit life cycle, headless initializability per D2) matters more than the tool and holds in both cases. Decide in Phase 0 spike, measured against a real streaming progress test on Linux + Android emulator.

**Spike evidence (T002, 2026-11-23, desktop/Linux only):** six boundary crossings (sync DTO, cursor paging, wall-clock progress stream, typed error enum, deliberate panic with process-survival, opaque handle with Drop count) all PASS live; `cargo test`/`clippy`/`fmt`, `flutter analyze`/`test`/`build linux` green. Boundary panic → Dart `PanicException` carrying the full Rust backtrace, runtime stays alive. Measured friction: async-by-default (sync = `#[frb(sync)]` opt-in); `u64 → BigInt` while `u32 → int`; streams require `StreamSink<T>` parameter style (`impl Stream<Item>` returns unsupported); enums pull in freezed; codegen silently skips unparseable fns unless `stop_on_error: true`. Full log in [plan/tasks/T002](../plan/tasks/T002-ffi-spike-desktop.md).

**DECIDED 2026-11-23 (from desktop evidence alone; Android leg rides T022 prep):** **D3 = flutter_rust_bridge v2** for every Dart↔Rust crossing.

- **Version pinning law:** codegen `2.13.0` == Rust crate `flutter_rust_bridge = "=2.13.0"` == pubspec `flutter_rust_bridge: 2.13.0`, all three lockstep. Codegen runs **repo-local** (`.tools/bin`, gitignored) — the machine-global `flutter_rust_bridge_codegen` v1.80.1 belongs to another project and must never be invoked here. Upgrades are a deliberate, three-place, same-day change.
- **Boundary contract unchanged** (DTO-only, explicit lifecycle, headless initializability per D2): the spike proved the tool can carry the contract, and the contract survives any future tool swap.
- **Invariant de-risking the Android deferral:** Kotlin → Rust calls are JNI + `extern "C"` **regardless of D3** — D3 governs the Dart↔Rust edge only, so D2's headless-init constraint is not held hostage by this decision.
- **Android assumption**: FRB v2 is vendor-supported on Android via its cargokit path (the same wrapper that built Linux in T002); re-validated at T022 prep (arm64 `.so`, emulator run, Kotlin headless-init prototype).
- **Escape-hatch criteria** — reassess D3 (per-crossing or whole bridge, falling back to manual JSON C ABI behind the same DTO contract) only when any of:
  1. FRB's build chain fails outright on a target platform after one bounded attempt (T022 prep is that first attempt for Android).
  2. A behavioral defect in the FRB runtime persists past one deliberate fix attempt within a task (e.g., panic-boundary regression, stream-cancellation leak).
  3. A hard product constraint (startup latency, binary size) whose cause is traced to FRB runtime overhead and that a thinner ABI demonstrably meets in a prototype.

  Escaping on a criterion does not weaken D2/D2.a duties nor the DTO discipline.

---

## D4 — Linux credential storage policy

Windows (Credential Manager / DPAPI) and Android (Keystore-backed APIs) are solid. Linux has **no guaranteed secret store**: Secret Service (gnome-keyring/KWallet) is absent on headless setups and bare WM configs.

**Options:**

1. Require a keyring service; refuse to store credentials otherwise (hard requirement, awkward on some Linux setups).
2. Keyring when present + explicit fallback for absent: encrypted file with a passphrase entered at connection setup (per-connection master secret; no fake machine-binding).
3. Keyring when present + plaintext file with loud, persistent warning (rejected as default; violates "never plaintext" principle).

**Recommendation:** option 2, with the degraded mode surfaced in the UI, not silent. Decision needed on: single-connection master secret vs per-connection secrets. Even for personal single-user use, nipping this now avoids inventing a migration path later. (Agreed in discussion.)

---

## D5 — B2 semantics verification list (fold into plan §16)

Traps that only show against the live service; Phase 0-adjacent, cheap to answer early:

- What exactly does S3 `DELETE Object` do in B2's emulation — hide vs permanent version deletion — versus native `b2_delete_file_version` and hide markers. **If it's permanent, a naive S3-path "Delete" destroys history silently and contradicts our version features.** (Moot if D1 native-only lands, but must be documented as a deliberate consequence.)
- Copy semantics: server-side copy vs copy+delete; move = copy + delete of source (fan-out for folders) with progress/cancel/resume per plan §6.
- Overwrite policy: B2 uploads are additive (each overwrite = new version) → storage accumulation is the *default* UX. Confirm that's intended, and where the UI surfaces it.
- Version restore semantics: restore = copy-into-place + (optionally) delete the newer version; define whether restore preserves the old version too.
- Hide-marker treatment in browse UI (folders with 1000-hidden-marker ceilings in listings).

---

## D6 — Editions: defer the product split

Keep `AppCapabilities` config plumbing from day one; **defer** Personal/Family as distributable editions to Phase 6 (and revisit if Phase 5 teaches otherwise). The real family differentiators (multi-connection UX, restricted keys) work within one edition; separate editions now is premature productization against plan §15's own principle. (Agreed in discussion.)

---

## D7 — Test architecture: where mock HTTP + test servers live (locked 2026-12-02)

**The in-crate mock HTTP server stays in `b2-client` (`error_flows.rs`, `#[cfg(test)]`); the harness crate keeps custody-level tests only** — parser JSON round-trips, identifier-guard assertions, ledger consistency, serde decode sanity. No HTTP test servers in harness.

Why (user question at T007 slice-5 gate, decided same day):
1. **Dependency direction:** the legal arrow is `harness → b2-client` (capture drives the client). If the mock lived in harness, b2-client's tests would need harness as a dev-dependency — the capture crate becomes a permanent CI dependency of the core client, inverting the layer and breaking the dep-clean done-condition (8 deps, verified `cargo tree` unchanged).
2. **Test seams stay off the public surface:** the mock hosts `authorize` via `with_realm` (`#[cfg(test)]`) — deliberately not a public API. Moving the tests into harness would force publicizing realm-swapping or a feature flag to reach it.
3. **Behavior tests live where the code lives:** replay-byte identity, Retry-After clamping, re-auth counts are b2-client laws; in-crate tests keep them green through refactors in place.
4. **Harness's real job is custody:** fixtures, capture discipline, guards — serde-level asserts, no sockets.

**Promotion criterion:** if a SECOND crate needs the same mock (expected first trigger: T010 engine tests), extract the mock into a shared dev-only crate (`testkit`) consumed as a dev-dependency by both — once, not copy-paste. Until then, in-crate per YAGNI.

---

## Minor gaps proposed for absorption into `over_view_plan.md`

- **Search semantics:** B2 has no server-side search; define scope (filtered scan over cached folder → bucket-wide cached → on-demand deep listing with progress) + cache freshness rules.
- **Filename ↔ object-key mapping:** deterministic (and reversible via DB-stored original key) sanitization; NFC Unicode; Windows-illegal characters on download.
- **Quota/usage display:** `b2_get_account_info` gives usage + caps; family users will want "how full is this" (missing from §9).
- **Error taxonomy:** provider errors → stable, user-facing error codes localized in the **core**, not bolted onto the UI (non-technical audience makes this a core responsibility).
- **Thumbnails:** no server-side resizing on B2; mobile photo previews need a deliberate strategy (ranged fetch vs full download vs thumb cache keyed by file ID + ETag).
- **Packaging reality (Android resolved, 2026-11-23):** Android ships as a **direct-APK sideload — Play Store is out of scope by decision** (user: "I don't plan on putting this on the Play store anyway"). Pleasant side effect: sidesteps the Play policy friction that killed the official Syncthing Android app (research_01 §4). Consequence to own: the update story is self-managed — manual reinstall now, in-app update check as a later option. Still open: Windows code signing (paid cert; optional if not distributing broadly) and Linux packaging choice (deb/Flatpak/AppImage).
- **Per-connection concurrency budgets:** global Tokio budget partitioned per connection so one account can't starve the others.
- **Retry/throttle policy per API** (native 401-refresh loop + 429 Retry-After), already implied by D1.

---

## Decision log

| ID | Decision | Status | Notes |
|---|---|---|---|
| D1 | Native-only thin client, no AWS SDK | Agreed (direction) | Sub-decisions resolved: from-scratch, in-workspace crate; extraction trigger written; capture-once testing strategy agreed |
| D2 | Engine = core-as-a-service + durable resume | Agreed | Spike acceptance criteria defined; hosting model confirmed against Syncthing wrapper source (`research_01_syncthing_android_hosting.md`); Android do-not-lose list written (§ D2.a); plan Phase 0 to absorb |
| D3 | FFI = FRB v2, 2.13.0 pin law (codegen/rust/pubspec lockstep, repo-local codegen); escape-hatch criteria recorded | **Decided 2026-11-23** | From desktop spike (T002); Android re-validation rides T022 prep; Kotlin→Rust stays JNI+`extern "C"` regardless |
| D4 | Linux credentials: keyring + passphrase-encrypted fallback | Agreed (option 2 direction) | Per-connection vs master secret still open |
| D5 | B2 semantics verification list | Agreed (verify list) | Native-only landing makes part of it moot; still document |
| D6 | Defer edition split | Agreed (defer) | Capability plumbing kept |
| D7 | Android distribution = direct APK sideload, no Play Store | Agreed (2026-11-23) | Update story self-managed; Windows cert / Linux packaging still open |

**Sources:** crates.io API search "backblaze b2" (2026-11-23); `backblaze-b2-client` README (github.com/SalahaldinBilal/backblaze-b2-client-rs).
