# CURRENT — working board

**Target:** T022 **main build — android service host** (user-invited evening 2026-12-09, window until ~3:00 CAT; computer-use carve-out granted in-thread). This thread = android ONLY — T018 s3 (deep search) runs in ANOTHER thread on this same checkout; commits stay surgical per-file.

**Tonight's checklist:**
1. [x] **s1 data-dir seam — LANDED `162f5e0` + on-device proof** (see T022 task file; emulator-5584 receipt `var/run/20261209/t022-s1/`): boots to connection page, `app.db`+wal under `files/backblaze-gui/`, owned by app uid.
2. [x] s2 — panic containment LANDED (`1c77772`): OnceLock hook chains the default behind greppable `[rust-panic]`/tag `b2bridge` via `__android_log_print`; installed right after RustLib.init. Device proof: boundary lab 6/6 PASS incl. boundary-panic, logcat carries the marker, process alive after (receipts t022-s2-logcat.txt + lab-run2.png).
3. [x] s3 — FGS skeleton LANDED (`ed05e82`): RuntimeService dataSync FGS + notification + START_STICKY with a logged null-intent seam; Dart boot starts it via the `runtime` MethodChannel (binding ensureInitialized law hit loud). Emulator: ServiceRecord isForeground=true id=42 types=0x1. Finding: shade suppresses the notification while POST_NOTIFICATIONS is runtime-ungranted — first-run request + loud degradation = item 6's slice.

3b. [x] s4 — notification permission at boot LANDED (`03d3241`, notification half of item 6): request when 33+ boots lack the grant, grant logged, fresh boot shows the FGS notification in the shade (`t022-s4/` receipts). Battery half stays open.
4. [x] Night ledger: emulator pid `338448` (headless, port 5584, swiftshader); app currently running standalone via monkey (flutter-run sessions rebuilt after each native change — pids `340591`→`360840`→`368165`→`371914`→`377569`→`384232` in `var/run/20261209/t022-s{1,3,4}/`; the last session was detached and the app force-stopped/relaunched for the grant re-proof).
5. [ ] Owe from daytime (unchanged): user owns push decision (~109 ahead), T030 s3 lanes A/B/C, one-pull T030 re-proof on desktop (running app PID 79606 predates T018).
Why: the POC proved the crossing but the app could not PERSIST on Android (no `$HOME`) — the seam is the first main-build item from POC-c's finding. Suites at landing: flutter 123 · app-core app_dirs+shared green (full app-core suite blocked by the OTHER thread's WIP test, not this slice) · bridge 21+1 · clippy 0 · analyzer clean. Board target updated `eec30c9` T018 tiers, `162f5e0` T022 s1.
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
