# CURRENT — working board

**Target:** night of 2026-12-07→08 — T017 UI POC landed and EYEBALLED by the user: **concept A
  (row-expansion) PICKED**, slice gate OPEN. Build order: T017 UI full slice (versions_surface wiring,
  offline widget tests) -> T014 browse pagination UI (s2, mocked entries-scale) -> T015 completion
  (history chips, drag-drop, reorder-law tests) -> T028 slices 1-3 (no design needed) -> download
  skeleton (BLOCKED on dedupe-ledger design — stays deferred unless user answers tonight).
**Window:** night of 2026-12-07 (started 00:45, user declared night): tier B live legs GO NOW (scratch
  buckets, passphrase = hard stop, captures → /tmp/cu-run-20261207/). Dedupe UX ANSWERED: settings
  gate or per-download selector — never a baked-in silent default. No POCs pending; T017 POC landed
  and windows closed by PID (leftover-desktop law added to AGENTS.md).
**Done recently:** T017 POC landed, concept A picked (user, live pass) · design pass locked (6c46698) ·
  T016 complete (engine 1-3 + UI 4a/4b/4c) · T017 engine slices landed · T028 designed · D-tier done
  (pushed, app.db zz-cleanup w/ backup, watcher re-enabled).
**Next:** land POC commits (feat + docs) → execute build order top-down, one slice at a time; per
  slice: green suites → two commits → update this file → bank memory. Live legs only when the user
  is asleep.
**Pointers:** `plan/index.md` master board · `plan/tasks/T*.md` per task (2026-12-07 design sections) ·
  memory search t016/t017 · POC state in /tmp/overnight-b2ui-state.md (regenerable).

<!-- Housekeeping (per AGENTS.md): update at every landing/interrupt; keep ≤15 lines (target, window, done, next, pointers); never journal here; the main run's thread writes it, side chats read. -->
