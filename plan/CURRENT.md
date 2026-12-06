# CURRENT — working board

**Target:** night of 2026-12-07→08 — **T028 S1+S2+S3 LANDED** (s1 `6e36267`/`3572456`,
  s2 `5f837b7`, s3 engine `35abcb5` + bridge `48ec786`, fmt commit `589ba7d`; suites b2-client
  50+18, app-core 183, bridge 18, frontend 79, analyze clean). Slice-4 UI waits for the user
  design pass. **LEG W FINDING (parked for morning):** phase0 kill+ledger PASS, phase1 registry
  repair 1/5 children (engine_surface.rs:1290 filter_map drops non-rehydrated Done children);
  fix shape in T016 task file.
**Window:** night of 2026-12-07 (user asleep ~00:50). Tier B live legs remain: T028 s1
  lifecycle round-trip fixture (`cargo run --example lifecycle_roundtrip`, scratch bucket,
  B2_KEY_ID/B2_APP_KEY), T017 real-bucket verification, T013 degraded-vault burst — passphrase
  prompt = hard stop. Dedupe UX ANSWERED: settings gate (Ask default / Skip identical / Always
  save-as-new + per-download override). **Night ops file: `plan/night-20261207.md` (durable,
  committed).** Raw leg logs → `var/run/`.
**Done recently:** T028 s1–s3 (lifecycle typed + walker/capability + TrashMove composite
  verbs) · T015 completion · T014 s2 · T017 UI full slice · T016 complete.
**Next:** download skeleton (T008 chain — last night item). Parked for morning: LEG W
  registry-repair fix, keyring unlock, push decision (origin `2fa8af8`, ~20 ahead), vault_status,
  T028 live fixtures.
**Pointers:** `plan/index.md` master board · `plan/tasks/T*.md` per task · memory search
  t028 / t016 / t017 · contract doc carries T028 s1+s3 wire-law lines.

<!-- Housekeeping (per AGENTS.md): update at every landing/interrupt; keep ≤15 lines (target, window, done, next, pointers); never journal here; the main run's thread writes it, side chats read. -->
