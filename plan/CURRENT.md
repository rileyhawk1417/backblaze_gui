# CURRENT — working board

**Target:** Tier-B live legs 2026-12-08 — **3 of 4 PASSED** (T028 s1 live round trip `29282fb` · T017 real-bucket
  verification `50ac996` · T013 degraded-vault proof `c190df8`); Leg W fix landed `838a875` + live rerun asserting.
  Suites: b2-client 50+18, app-core 183, bridge 18, frontend 79; clippy 0, fmt clean.
**Running:** big copy Pass A re-launched 08:32 UTC, PID 352815 (`var/run/20261207/copy-leg/phase1-rerun.pid`,
  4-h budget) — resumed at the absorbed ceiling 20/56; earlier run died in honor at the old 2-h
  `timeout 7200` wall; ETA ~11:15 UTC; completing it closes the T015 multi-GB e2e.
**Done (this work window):** night 2026-12-07→08 build order — T016 complete (UI 4a–4c + Leg W fix) · T017 UI +
  live verification · T014 s2 · T015 completion · T028 s1–s3 + s1 wire law · T029 skeleton designed ·
  T013 degraded-vault proof. Board and task files all updated `e0ee81d`-chain.
**Next (user's call):** push decision (origin `2fa8af8`, ~35 ahead) · T028 slice-4 UI design pass ·
  T029 slice confirmation (3 open questions in task file) · T017 POC-drop sign-off · keyring unlock +
  `vault_status` rerun (probe says keyring PRESENT).
**Pointers:** `plan/index.md` board · `plan/night-20261207.md` night log · contract doc = T028 s1 wire law ·
  memory: tier-b-live-legs-2026-12-08 · t028-s1-wire-law · leg-w finding.

<!-- Housekeeping (per AGENTS.md): update at every landing/interrupt; keep ≤15 lines (target, window, done, next, pointers); never journal here; the main run's thread writes it, side chats read. -->
