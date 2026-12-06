# CURRENT — working board

**Target:** night of 2026-12-07→08 — **OFFLINE BUILD ORDER COMPLETE.** T017 UI (83a6d7c/bf38894) ·
  T014 s2 (5053293/5b99467) · T015 completion (af43018/ab792f3) · **T028 s1–s3** (6e36267/3572456 ·
  5f837b7 · 35abcb5/48ec786 · 589ba7d) · **T029 download-UX skeleton designed** (dedupe settings gate
  LOCKED, task file + index landed `9a0d322`-chain). Suites: b2-client 50+18, app-core 183, bridge 18,
  frontend 79; clippy 0, fmt clean, analyze clean.
**Tier B live legs — BLOCKED on secrets, for morning:** T028 `examples/lifecycle_roundtrip.rs`
  (scratch bucket, B2_KEY_ID/B2_APP_KEY not in env), T017 real-bucket verification, T013
  degraded-vault burst, T015 multi-GB e2e (rides T016 S2 budget). Passphrase prompt = HARD STOP.
**LEG W FINDING (parked):** phase0 kill+ledger PASS; phase1 registry repair 1/5 — root cause
  `engine_surface.rs:1290` filter_map drops non-rehydrated Done children; fix shape in T016 task file.
**Done recently:** T028 s1–s3 + T029 skeleton · T015 completion · T014 s2 · T017 UI · T016 complete.
**Next (user's call):** T029 slice plan confirmation (open questions in the task file) · T028 slice-4
  UI design pass · push decision (origin `2fa8af8`, ~25 ahead) · keyring unlock · vault_status ·
  Leg W fix+rerun.
**Pointers:** `plan/index.md` board · `plan/night-20261207.md` full night log · memory search
  t028 / t029 / t016 / t017 · contract doc carries T028 s1+s3 wire-law lines.

<!-- Housekeeping (per AGENTS.md): update at every landing/interrupt; keep ≤15 lines (target, window, done, next, pointers); never journal here; the main run's thread writes it, side chats read. -->
