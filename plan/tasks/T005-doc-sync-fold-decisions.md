# T005 — Doc sync: fold agreed decisions back into `over_view_plan.md`

- **Status:** `done` (2026-11-29 — folds E1–E15 executed on `over_view_plan.md`, 23 edits; strike banner on `plan_review_01.md`)
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** none (run early; refresh after D3/D5 resolve)

## Goal

`over_view_plan.md` stays the single coherent brief: agreed decisions from `plan_review_01.md` are folded in, folded items struck from the review doc per its own protocol.

## Approach

- Fold (currently agreed): D1 stack change (drop AWS SDK as default; native-only client + optional future S3), capture-once testing strategy, D2/D2.a engine requirements + Android research pointer, D4 credential policy, D6 capability plumbing/deferred split, D7 direct-APK distribution (§13 update strategy), minor gaps now mapped to plan tasks (see index mapping table).
- Update §3 (stack table), §5 (workspace — trimmed layout), §10 (Android strategy + `research_01` link), §13 (FFI decided per D3 + packaging per D7), §16 (risks: several now answered — mark them), add a §16.5 verification checklist pointer to `contract_b2_behaviour.md`.
- Strike from `plan_review_01.md` what got folded; keep open items (D3, D5, open questions) flagged.
- Preserve source docs (skill rule): this task edits them deliberately as its outcome — that's the point of the task, not a violation.

## Done-conditions

- [x] `over_view_plan.md` reflects all agreed decisions; no contradicting text remains (grep: 0 "AWS SDK" mentions left)
- [x] `plan_review_01.md` carries no already-folded items except explicitly-open ones (strike banner + open list added)
- [x] No resolution mentioned only in chat — every agreed decision is in a doc

