# T015 — Transfer UX + directory up/down + error presentation

- **Status:** `not-started`
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md), [T011](T011-durable-checkpoints-resume.md)

## Goal

Desktop transfer experience: queue view, drag-and-drop, **directory uploads/downloads** (recursive walk + fan-out), pause/cancel in the UI, and error presentation from the taxonomy. Completes the desktop MVP slice (~T001–T015 per the effort guide).

## Approach

- Transfer queue screen: active/history, per-file and aggregate progress, pause/cancel, retry affordances (plan §9 transfer management list).
- Drag-and-drop + folder picker upload; download-to-folder with directory recursion.
- Directory fan-out reuses the engine's job model — one parent job with children; partial failure keeps completed parts (recovery per §6: "do not pretend operations are atomic").
- **Error presentation:** taxonomy codes (T007) → localized strings from the core; UI shows human sentence + expandable detail. No raw HTTP status text for the family audience (§1).
- Desktop notification on completed/failed transfers (OS-native, minimal).

## Done-conditions

- [ ] Multi-GB directory upload runs, is pausable/cancelable/resumable end-to-end
- [ ] Failed sub-file in a directory transfer doesn't wedge the batch; retry completes it
- [ ] All engine error states render as human sentences (taxonomy mapping review)

