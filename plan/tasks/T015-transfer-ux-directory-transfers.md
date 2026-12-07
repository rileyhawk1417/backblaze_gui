# T015 — Transfer UX + directory up/down + error presentation

- **Status:** `in-progress` — slice 1 (**engine data layer: directory fan-out + error sentences**) landed; the queue screen, drag-and-drop, and presentation polish await the user design pass. **Completion slice landed** 2026-12-05 (`af43018`/`ab792f3`): Active/History chips + durable history read + drop-to-enqueue. **Remaining tail: big-file byte-exact download-hash leg** — everything else of the e2e is closed (2026-12-08): `411 length_required` fix landed `b487869` (b2-client sends explicit `Content-Length: 0`; empty-marker stored sha1 `da39a3…` on the wire) · resume+retry law rerun absorbed all children · **engine prefix-drop fix** landed `4f53d61` (`enqueue_upload_directory` planned bare rel keys — `t016-copy-live/` came back empty with five bare keys at the bucket root; children now join `{key_prefix}{rel}`, unit-tested) · **prefix law LIVE-proven** by `dir_probe` (prefix/rel keys + zero-byte child + sha1/length lanes on the wire, probe deleted after capture) · smalls + marker byte-exact via server-recorded sha1 · the 5.2 GiB large file carries `contentSha1: "none"` (B2 large-file law), so its byte-exact proof is a detached download-hash leg (log `var/run/20261208/big-verify/`, expected `a9df38e7…`)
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

## Slice 1 (engine data layer) — the landed laws

`crates/app-core/src/engine/batch.rs` + facade methods; pure-layer tested (walk + derivation + destination mapping), engine job laws untouched.

1. **Batches are GROUPINGS, not new job kinds.** A directory transfer fans out
   normal engine jobs (six-state law, T011 durable checkpoints, per-child
   pause/resume/cancel all free). The batch registers child ids
   (`TransferEngine.batches`) and derives aggregates from live snapshots on
   every read — state that could drift is never stored.
2. **Directory upload** (`enqueue_upload_directory`): walk the local tree
   (files only, sorted deterministically, symlinks skipped, permission errors
   LOUD — a silently-skipped entry would lie about what transferred); empty
   dir fails loud before any job exists. Every file becomes a child job whose
   remote key IS the relative path (folders are key prefixes, T014) stored
   **verbatim**; content type is `b2/x-auto` (server guesses from extension,
   B2's documented behavior). Part planning reads the auth snapshot ONCE for
   the whole batch — multi-GB children get the same big-file slice plan as
   single-file uploads.
3. **Directory download** (`enqueue_download_directory`): fan-out from the
   T014 CACHED view under the prefix — what the user SAW is what downloads;
   a remotely-deleted key still downloads-or-fails-loud per child.
   Destinations mirror relative keys with `display_name_of` applied PER PATH
   COMPONENT (T006 mapping law's download leg); distinct keys that sanitize
   identically get `-1`, `-2`… before the leaf extension — no child ever
   overwrites another (tested). Parent dirs are created up front; IO errors
   fail loud at enqueue time.
4. **Partial failure is structural.** Children settle independently;
   nothing "rolls back" a completed child. `BatchState::Failed` means ≥1
   failed child with the rest settled — `retry_batch_failed` requeues ONLY
   failed children (completed parts are never re-sent; a source that keeps
   failing keeps failing loudly — nothing re-plans behind the user's back).
5. **Batch controls** (`pause/resume/cancel_batch`) command each child
   through the EXISTING engine verbs — queued children settle inline,
   running ones take it at the next checkpoint boundary (T010 law).
6. **Aggregate honesty.** `BatchSnapshot.bytes_total` = sum of what children
   have REVEALED so far (small jobs reveal 0 until claim) — display with the
   per-child rows, never as a total promise; counts (`children_total/done/
   failed`) are exact. A batch id never registered is `Local` at the bridge.
7. **Error sentences** (`app_core::error_sentences::sentence_for`): THE review-
   able, localizable table — taxonomy kinds (`transport`/`invalid_response`/
   `local`) + the B2 code corpus we flow (+ honest code-preserving fallback);
   bridge exposes `errorSentence(code)`. Engine job failure TEXT stays the
   raw rendered detail (the expandable detail leg); codes-bearing paths get
   sentences at display time.

## Done-conditions

- [ ] Multi-GB directory upload runs, is pausable/cancelable/resumable end-to-end — data layer landed (law 2/5: big-file plan + per-child checkpoints + batch verbs); the END-TO-END check rides the queue-screen design pass — END-TO-END check deferred to the live tier-B leg (T016 S2 budget)
- [x] Failed sub-file in a directory transfer doesn't wedge the batch; retry completes it — landed (laws 1/4; derivation test pins the Failed state, `retry_batch_failed` requeues only failures); live proof when the UI ships
- [x] All engine error states render as human sentences (taxonomy mapping review) — the mapping table landed; review `error_sentences.rs`, wire at the design pass



## Completion slice — design agreed (2026-12-07 morning, user pass)

- History surface: filter-chip row (Active / History) over the landed engine history rows —
  approved.
- Drag-and-drop enqueue rides the OS-picker enqueue path (T012 slice-2 follow-up form) — approved.
- NEW TEST LAW (user): any UI-side reordering (sort/filter of the queue) must stay coherent
  with the engine event stream — the freshest-wins law (T016 4c) means UI order is a VIEW
  concern; widget tests pin that reorder/sort does not fight live updates.
- The multi-GB directory end-to-END check rides the live leg (tier B approved) merged into
  the T016 S2 ~5.2 GB budget (one synthetic tree drives both) — agreed.

### COMPLETION SLICE LANDED (2026-12-08 night, mocked) — af43018 / ab792f3

- Active/History `SegmentedButton` chips on `transfers_page.dart` — filtering is a VIEW
  concern; engine events keep landing on the state maps either way (freshest-wins law),
  so switching chips re-renders the exact current truth, no fighting, no dupes.
- History rows come from the DURABLE `transfer_history` table: `db.list_history(limit)`
  (newest-first) + best-effort bridge fn `list_transfer_history(limit)` (broken db →
  empty vec, matches the DbHistory sink law) + FRB-generated
  `TransferHistoryRowDto`. Rows: kind icon · name (remote key, local path fallback) ·
  bytes · outcome chip (completed/cancelled/failed) · error sentence when present.
- `refreshHistory()` is a lazy one-shot in `app_state.dart` (limit 200, `historyLoaded`
  guard, failed read leaves load marked → never spins); chip switch never re-reads.
- Drag-and-drop enqueue via `desktop_drop: ^0.5.0` rides the OS-picker seams:
  `applyDroppedPathToEnqueueForm` — dropped folder = destination pick, dropped file =
  source pick with name prefilled (test-verified with real temp file/dir).
- Reorder-law test pinned (user law): engine events landing while History is shown stay
  coherent when Active returns — new batch renders once, children never leak into the
  flat standalone list.
- Suites: app-core 175, bridge 16, frontend 79 (5 new), analyze clean, both `--skip`
  fences observed.
- Still open: multi-GB end-to-end rides the tier-B live leg (T016 S2 budget); history
  rows currently have no per-row verb menu (future decision if wanted).
