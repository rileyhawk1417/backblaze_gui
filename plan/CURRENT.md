# CURRENT — working board

**Target:** **CLOSE THE TAILS — then the Desktop MVP (T001…T015) is complete.**
Board swept `33474ee` (all 29 rows truthed). T029 complete (s1–s4, `994ecd0` +
`d24e285`); suites flutter **+109** · app-core **197** · bridge 18 · b2-client 50 ·
clippy 0 · fmt clean · analyzer clean.

**The tails (in close-off order):**
1. **T015 e2e (machine-owned, first):** Tier-B big copy COMPLETED (56/56 parts,
   history-done); leg died on the zero-byte child `empty-marker.bin` —
   `411 length_required`: empty-body upload must send explicit `Content-Length: 0`.
   Fix b2-client (+ zero-byte fixture test + contract-doc line) → rerun the leg's
   resume → byte-exact verify → mark complete → archive scratch copy → **T015 done,
   MVP done**.
2. **T028 restore-trust legs (machine-owned):** copy-of-a-HIDDEN-version restore
   capture + auto-hide-after-1-day/purge-lag confirmation on a scratch bucket
   (lifecycle roundtrip leg already live-proven `29282fb`).
3. **T013 keyring-unlocked live gate rerun (user owns the unlock).**
4. **T007 user-owned decode suite · T012 Windows runtime smoke (user's VM)** —
   parked until the user drives them.

**Running:** nothing (copy leg PID 456182 ended: big file done, empty-marker 411).

**Next (pending user calls):** push (origin `2fa8af8`, ~48 ahead) · post-tails task
pick (T018 search / T019 sharing / T020 quota are dep-ready).

**Pointers:** `plan/index.md` board (swept) · `plan/tasks/T015-transfer-ux-directory-transfers.md`
(411 finding) · `plan/tasks/T028-recycle-bin.md` (remaining legs) · memory:
tier-b-live-legs, t029 s1–s4 landed notes.
