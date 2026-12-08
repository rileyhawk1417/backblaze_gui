# CURRENT — working board

**Target:** T022 **prep-rider POC — Android headstart** (user-invited, night 2026-12-08→09): bridge `.so` for android in an emulator + headless Kotlin-init prototype (FRB/cargokit D3 re-validation). Night file = `plan/night-20261208.md` (ticking ops file, watcher `night-watch-20261208` every 20 min). Machine tail meanwhile: T028 waiter pid `727594` on cap reset drives restore leg → sweep → timing arm; T030 s2's contract reset-convention line lands when the probe fires. T030 s2 itself LANDED 2026-12-08 (`497369a`+`0dc0b37`): receipt in the s2 block below.

**Tonight's checklist (night file is the truth; items here so nothing gets lost):**
1. [x] POC-a: bridge `.so` for `aarch64-linux-android` (cargo-ndk, NDK 28.2; x86_64 add-on if the emulator image wants it; one bounded attempt, then document per T003 escape-hatch).
2. [x] POC-b: wire the `.so` into `frontend/android` (jniLibs prebuilt for the prototype; cargokit decision documented for T022 proper).
3. [x] POC-c: own AVD `b2ui-prep-35` on port 5584 (deviation: API-36 x86_64 image — only ones provisioned; receipt in T022 file), flutter apk debug boots, RustLib init + one bridge call round-trips ON DEVICE.
4. [x] POC-d (the real ask): headless Kotlin init — load .so, one FRB extern "C" call, one event, NO Flutter engine; logcat proof. Blocked >50 min → park for morning per block-and-move-on law.
5. [x] Machine tails — closed at sunrise with the outcome: watcher relaunched the waiter ×20 mechanically (ledger in the night file); cap reset NEVER observed (probe 403→404, http=200 ×0) so the contract line + restore leg stay parked; timing observer never armed (still scheduled, no-ops until armed). Morning owes the waiter early-death diagnosis — genuine setsid session leaders still died in their first sleep window, ×20 consecutive.
6. [x] Morning handoff (06:29 CAT): night file has the "Morning handoff" section + full ledger; board rows T022/T028/T030 synced; PUSH STILL HELD (user decision).
Why: the T028 restore leg died on the account's exhausted daily download cap
(`b2_copy_file` → 403 `download_cap_exceeded`) and the UI had zero visibility of it.
Research verdict: B2 has NO usage/caps API for normal accounts (caps = console-only;
only live lane = console scrape with account email+password — parked as T030 s3 behind
user decision). The app now counts its own wire bytes per UTC day AND lets the user
declare a GB cap from the console page; the card speaks the wall plainly.
**s2 receipt:** cap seam `get/set_daily_download_cap` (pref `download.daily_cap_bytes`, GB console units, unparsable = unset); card states reading→unset explainer→percent with warn ≥80% / loud ≥95% (sentences, never color-alone) + whole-GB editor; `download_cap_exceeded` owns a reset sentence (pinned verbatim); cap-hit day stamps on `TransferEventDto_Failed` (substring `download_cap_exceeded` in the raw engine failure), best-effort pref, in-memory day wins. Suites flutter **+118** · app-core **201** · bridge 18 · clippy 0 · fmt/analyzer clean. Live reset observation pending (T028 waiter = sensor).
**s2 tail-fix (`0dc0b37`):** engine-surface + db-parent tests now serialize on one process-wide lock — parallel boot-repair passes raced ledger rows (skipped children vanished between reads) and a double migration ("table connections already exists"); 3 consecutive combined sweeps green after 2 flaky failures.
**Tails: T028 legs (machine, ARMED) · T013 keyring-unlocked gate (user) · T007/T012 (user-driven, parked).**
Board swept `33474ee`. T015 e2e CLOSED 2026-12-08 with byte-exact proof: 411 fix `b487869` · engine prefix-drop fix `4f53d61` (+ unit test + `dir_probe` live probe) · big-file stream-hash leg matched `a9df38e7022c196f…` · all leg scratch removed (5 bare keys + local tree). Suites flutter **+109** · app-core **198** · bridge 18 · b2-client 51+18 · clippy 0 · fmt clean · analyzer clean.

**The tails (in close-off order):**
1. ~~T015 e2e~~ — **CLOSED 2026-12-08, byte-exact** (see T015 task file for the full receipt).
2. **T028 restore-trust legs (machine-owned, ARMED):** the restore leg 403'd mid-copy on the exhausted daily download cap (T015's 5.5 GB verify ate it — cap-interaction contract line landed). Waiter loop probes the cap every 30 min (pid `727594`, detached via setsid after the session-child death 2026-12-08, `var/run/20261208/trash-legs/loop.pid`/`loop.log`): on first 200 → rerun leg (copy-of-HIDDEN-version proof) → sweep leftovers → arm the timing fixture. An 8 h read-only scheduled observer then captures auto-hide + purge-lag flips and lands close-out docs itself (self-cancels on capture or 96 h).
3. **T013 keyring-unlocked live gate rerun (user owns the unlock).**
4. **T007 user-owned decode suite · T012 Windows runtime smoke (user's VM)** —
   parked until the user drives them.

**Cut 2026-12-09 (audit):** T028 leg machinery retired — waiter loop dead (7+ systemic early-deaths, diagnosis abandoned), probe object 404'd (fixture drift), scheduled observer deleted. Restore-trust + lifecycle roundtrip stood live-captured on 2026-12-08; timing observation stays a doc-sourced `≈` (see T028 audit + contract cut note). T028 is COMPLETE.

**Next (pending user calls):** push (origin `2fa8af8`, ~100 ahead) · **T030 slice 3 — ON HOLD 2026-12-09 (user reviewing lanes A/B/C: in-product scrape vs harness-only vs usage-reports)** · next desktop pick: T018 search / T019 sharing / T020 quota (all unblocked).

**Closed 2026-12-09 midday (user present):** T030 bookkeeping + live leg — contract-doc cap paragraph landed, task-file ticks + live-leg receipts, memory consolidated to project scope, AND the live pull exposed the download-lane ledger bug: settled downloads carried `total_bytes = 0` forever (s1 caveat 2, made real by job 50048). Fixed at the settle seam (received `bytes_done` rides history; engine-proven via CaptureSink + summary tests); upload lane verified live in `app.db` (`upload_bytes = 40568` = 4×10142). Suites app-core **203** · clippy 0 · fmt clean. Card's download lane counts from next app rebuild; one pull re-proves end-to-end when convenient.

**Closed 2026-12-09 afternoon — T018 s1+s2 (search tiers 1–2):** tier-2 cached bucket search landed end to end — data seam `search_cached` (`e7e37ef`: casefold substring over `object_cache`, stamp age + honest truncation, empty ≠ absence) and the pane UI (`2833a7e`: one field, folder-filter note / bucket-search results card, Ctrl+F). Suites app-core **208** · bridge 21 · flutter **123** · clippy 0 · fmt/analyzer clean. Remaining: s3 tier-3 deep walk (engine job, progress + cancel), s4 polish. **Next (pending user calls):** push (origin `2fa8af8`, ~108 ahead) · T030 s3 lanes A/B/C · one pull on the rebuilt app re-proves the T030 download ledger fix (dylib still pre-T018).

**Closed 2026-12-09 morning (user present):** keyring unlock tails — ring alive+unlocked, `keyring_roundtrip_against_the_default_store` ran for real, app-core 201 green ×2 with the test participating, bridge 19, b2-client 51+18, vault_live 4 legs; T010+T013 tails closed on evidence.

**Pointers:** `plan/index.md` board (swept) · `plan/tasks/T015-transfer-ux-directory-transfers.md`
(411 finding) · `plan/tasks/T028-recycle-bin.md` (remaining legs) · memory:
tier-b-live-legs, t029 s1–s4 landed notes.
