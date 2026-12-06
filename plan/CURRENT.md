# CURRENT — working board

**Target:** night of 2026-12-07→08 — **T017 UI LANDED (83a6d7c/bf38894) + T014 s2 LANDED
  (5053293/5b99467) + T015 COMPLETION LANDED (af43018/ab792f3, suites 175/16/79, analyze clean)**.
  Next per build order: T028 slices 1-3 (trash-prefix design locked) -> download skeleton
  (deferred). **LEG W FINDING (parked for morning):** phase0 kill+ledger PASS, but
  phase1 registry repair returned 1/5 children (copy_live.rs:432 assert) — live batch-registry
  repair law violation under T016 slice 3; fix shape in T016 task file.
**Window:** night of 2026-12-07 (user asleep ~00:50, "B tier is prime for nighttime which is now"): tier B
  live legs GO (scratch buckets, passphrase = hard stop). Dedupe UX ANSWERED: settings gate —
  Ask (default) / Skip identical / Always save-as-new + per-download override; never a baked-in
  silent default. No POCs pending; T017 POC landed, windows closed (AGENTS.md leftover-desktop law
  `20e09f0`). **Night ops file: `plan/night-20261207.md` (durable, committed — /tmp banned for
  state): phase, build-order checklist, process ledger, watcher rules, tick log.** Raw leg logs →
  `var/run/` (git-ignored).
**Done recently:** T015 completion (history chips + drop-enqueue + reorder-law tests) · T014 s2
  pagination · T017 UI full slice · T016 complete · T028 designed · D-tier done (pushed, watcher).
**Next:** T028 slices 1-3 top-down (trash-prefix B locked; recycle-bin engine + UI + lifecycle
  round-trip mocked), then download skeleton — per slice: green suites → two commits → update this
  file → bank memory. Parked for morning: LEG W registry-repair fix (T016 task file), keyring
  unlock, push decision (origin 2fa8af8, 14 ahead). Live legs only when the user is asleep.
**Pointers:** `plan/index.md` master board · `plan/tasks/T*.md` per task (2026-12-07 design sections) ·
  memory search t016/t017 · POC state in /tmp/overnight-b2ui-state.md (regenerable).

<!-- Housekeeping (per AGENTS.md): update at every landing/interrupt; keep ≤15 lines (target, window, done, next, pointers); never journal here; the main run's thread writes it, side chats read. -->
