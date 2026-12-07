# CURRENT — working board

**Target:** ~~T030 s1~~ **s1 CODE LANDED 2026-12-08** — usage ledger + Connection card. Next slice: **T030 s2 — user cap + % guardrails + `download_cap_exceeded` sentence.**
Why: the T028 restore leg died on the account's exhausted daily download cap
(`b2_copy_file` → 403 `download_cap_exceeded`) and the UI has zero visibility of it.
Research verdict: B2 has NO usage/caps API for normal accounts (caps = console-only;
only live lane = console scrape with account email+password — parked as T030 s3 behind
user decision). So the app counts its own wire bytes per UTC day (`daily_usage` table,
hooks at the engine Completed transition), Connection page card "Wire used today ↑↓
(+server-side)"; s2 = user-declared cap + % guardrails + `download_cap_exceeded`
sentence (currently falls to the generic fallback — s2 fixes). Board tails below stay
as listed; the T028 machine-leg machinery keeps running while T030 lands.
**s1 receipt:** ledger rides `DbHistory.record` inside the settle transaction (engine stays usage-blind; no core.rs hook); `daily_usage` = schema Step 6 (nine tables); read `Database::usage_days` → `UsageDayDto` (BigInt) → `_UsageSection` card in the connected block (loads on first build; event hook refreshes on completed transfers). Suites flutter **+111** · app-core **200** · bridge 18 · clippy 0 · fmt/analyzer clean. Caveats in the task file: planned-unknown downloads under-count; live numeric proof rides the T028 legs (cap legs moved no bytes today).
**Tails: T028 legs (machine, ARMED) · T013 keyring-unlocked gate (user) · T007/T012 (user-driven, parked).**
Board swept `33474ee`. T015 e2e CLOSED 2026-12-08 with byte-exact proof: 411 fix `b487869` · engine prefix-drop fix `4f53d61` (+ unit test + `dir_probe` live probe) · big-file stream-hash leg matched `a9df38e7022c196f…` · all leg scratch removed (5 bare keys + local tree). Suites flutter **+109** · app-core **198** · bridge 18 · b2-client 51+18 · clippy 0 · fmt clean · analyzer clean.

**The tails (in close-off order):**
1. ~~T015 e2e~~ — **CLOSED 2026-12-08, byte-exact** (see T015 task file for the full receipt).
2. **T028 restore-trust legs (machine-owned, ARMED):** the restore leg 403'd mid-copy on the exhausted daily download cap (T015's 5.5 GB verify ate it — cap-interaction contract line landed). Waiter loop probes the cap every 30 min (pid `536107`, `var/run/20261208/trash-legs/loop.log`): on first 200 → rerun leg (copy-of-HIDDEN-version proof) → sweep leftovers → arm the timing fixture. An 8 h read-only scheduled observer then captures auto-hide + purge-lag flips and lands close-out docs itself (self-cancels on capture or 96 h).
3. **T013 keyring-unlocked live gate rerun (user owns the unlock).**
4. **T007 user-owned decode suite · T012 Windows runtime smoke (user's VM)** —
   parked until the user drives them.

**Running:** T028 leg machinery — cap-probe waiter pid `536107` (every 30 min; on cap reset: restore leg → sweep → timing arm; log `var/run/20261208/trash-legs/loop.log`) and the 8-h read-only scheduled observer `t028-timing-observer` (captures hide→purge stages, lands close-out docs, deletes itself on capture or 96 h).

**Next (pending user calls):** push (origin `2fa8af8`, now ~54 ahead) · next task
pick (T028 restore-trust legs are machine-driven; T018 search / T019 sharing /
T020 quota dep-ready) · T013 keyring unlock is still the user's key-turn.

**Pointers:** `plan/index.md` board (swept) · `plan/tasks/T015-transfer-ux-directory-transfers.md`
(411 finding) · `plan/tasks/T028-recycle-bin.md` (remaining legs) · memory:
tier-b-live-legs, t029 s1–s4 landed notes.
