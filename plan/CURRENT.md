# CURRENT — working board

**Target:** **TAILS: #1 CLOSED — Desktop MVP (T001…T015) COMPLETE. Remaining tails: T028 restore-trust legs (machine), T013 keyring-unlocked gate (user), T007/T012 (user-driven, parked).**
Board swept `33474ee`. T015 e2e CLOSED 2026-12-08 with byte-exact proof: 411 fix `b487869` · engine prefix-drop fix `4f53d61` (+ unit test + `dir_probe` live probe) · big-file stream-hash leg matched `a9df38e7022c196f…` · all leg scratch removed (5 bare keys + local tree). Suites flutter **+109** · app-core **198** · bridge 18 · b2-client 51+18 · clippy 0 · fmt clean · analyzer clean.

**The tails (in close-off order):**
1. ~~T015 e2e~~ — **CLOSED 2026-12-08, byte-exact** (see T015 task file for the full receipt).
2. **T028 restore-trust legs (machine-owned):** copy-of-a-HIDDEN-version restore
   capture + auto-hide-after-1-day/purge-lag confirmation on a scratch bucket
   (lifecycle roundtrip leg already live-proven `29282fb`).
3. **T013 keyring-unlocked live gate rerun (user owns the unlock).**
4. **T007 user-owned decode suite · T012 Windows runtime smoke (user's VM)** —
   parked until the user drives them.

**Running:** nothing (big-verify download leg completed `a9df38e7…` = byte-exact PASS;
PID 510555 ended).

**Next (pending user calls):** push (origin `2fa8af8`, now ~54 ahead) · next task
pick (T028 restore-trust legs are machine-driven; T018 search / T019 sharing /
T020 quota dep-ready) · T013 keyring unlock is still the user's key-turn.

**Pointers:** `plan/index.md` board (swept) · `plan/tasks/T015-transfer-ux-directory-transfers.md`
(411 finding) · `plan/tasks/T028-recycle-bin.md` (remaining legs) · memory:
tier-b-live-legs, t029 s1–s4 landed notes.
