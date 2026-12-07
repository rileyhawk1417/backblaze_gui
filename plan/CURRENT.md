# CURRENT — working board

**Target:** T028 slice 4 (recycle-bin UI) **LANDED `2de4185`** — trash page (5th rail), connection-page
  per-bucket recycle toggle, delete-verb swap, typed-word confirms; design locks `d729ca2`, POC-drop `763863a`.
  Suites: flutter 84/84, app-core 187, bridge 18, b2-client 50; clippy 0, fmt clean.
**Running:** big copy Pass A (PID 352815, `phase1-rerun.pid`) — 40/56 parts absorbed, ~35 min to
  finish; close-out = mark job complete + archive the scratch copy (closes T015 multi-GB e2e).
**Next (pending user calls):** push decision (origin `2fa8af8`, now ~38 ahead) · T029 slice 1 build
  (laws locked `d729ca2`: size+sha1 always, dir override, destination remembers-last) · slice-4 polish:
  relative+absolute purge format + near-deadline restore risk line (wording-only).
**Pointers:** `plan/index.md` board · `plan/tasks/T028-recycle-bin.md` (s4 LANDED section) ·
  `plan/tasks/T029-download-ux.md` (locks) · memory: tier-b-live-legs-2026-12-08.

<!-- Housekeeping (per AGENTS.md): update at every landing/interrupt; keep ≤15 lines (target, window, done, next, pointers); never journal here; the main run's thread writes it, side chats read. -->
