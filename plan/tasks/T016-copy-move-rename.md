# T016 — Copy / move / rename + multi-object fan-out

- **Status:** `not-started`
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md), [T007](T007-client-auth-session-core-calls.md) — copy_file semantics from T004 verdict

## Goal

Rename/move/copy with B2's real semantics (plan §6): rename = copy + delete, folder moves = multi-object fan-out with progress/failure handling — never fake-atomic.

## Approach

- Server-side `b2_copy_file` (and `b2_copy_part` constraints from T004) where it fits; move = copy + delete of source.
- Folder move/rename: engine job fan-out (like T015 directories), progress + cancel + **recovery**: interrupted move re-derives pending items from DB state; no half-moved-folder mysteries.
- Overwrite policy per D5 verdict: version accumulation is the default UX — surface it in the move/rename confirm dialog (review doc D5 point 3).
- Cache updates on completion; originals re-listed not assumed (§12 freshness).

## Done-conditions

- [ ] Rename/move/copy work for single files and folders including large folders
- [ ] Interrupted folder move resumes to a correct end state (kill-test style verification)
- [ ] UI copy matches version-accumulation reality (no silent data loss language)

