# CURRENT — working board

**Target:** **CLOSE THE TAILS — then the Desktop MVP (T001…T015) is complete.**
Board swept `33474ee` (all 29 rows truthed). T029 complete (s1–s4, `994ecd0` +
`d24e285`); suites flutter **+109** · app-core **197** · bridge 18 · b2-client 50 ·
clippy 0 · fmt clean · analyzer clean.

**The tails (in close-off order):**
1. **T015 e2e (machine-owned, last lane running):** 411 fix landed `b487869` + engine prefix-drop fix landed `4f53d61` (leg caught the bug: dir uploads planned bare rel keys → bucket-root dump; children now `{key_prefix}{rel}`, unit test + `dir_probe` live probe both PROVEN — probe keys deleted after capture). Smalls + empty marker byte-exact via server-recorded sha1 (marker sha `da39a3…`). The 5.2 GiB large file carries `contentSha1: "none"` (B2 law), so byte-exact = detached stream-hash download leg **RUNNING** (`var/run/20261208/big-verify/`, pid-pinned, 5 h cap, expected `a9df38e7022c196f…`). When it lands matching → mark T015 complete → **MVP done**.
2. **T028 restore-trust legs (machine-owned):** copy-of-a-HIDDEN-version restore
   capture + auto-hide-after-1-day/purge-lag confirmation on a scratch bucket
   (lifecycle roundtrip leg already live-proven `29282fb`).
3. **T013 keyring-unlocked live gate rerun (user owns the unlock).**
4. **T007 user-owned decode suite · T012 Windows runtime smoke (user's VM)** —
   parked until the user drives them.

**Running:** big-file download-hash verify leg — pid `494383` (log
`var/run/20261208/big-verify/sha1.log`; kill strictly by that PID if it must die).

**Next (pending user calls):** the five bare keys at the bucket root (the pre-fix
upload artifacts; ~5.2 GiB) — user-owned: leave / move under the prefix / delete ·
push (origin `2fa8af8`, now ~50 ahead) · post-tails task pick (T018 search /
T019 sharing / T020 quota are dep-ready).

**Pointers:** `plan/index.md` board (swept) · `plan/tasks/T015-transfer-ux-directory-transfers.md`
(411 finding) · `plan/tasks/T028-recycle-bin.md` (remaining legs) · memory:
tier-b-live-legs, t029 s1–s4 landed notes.
