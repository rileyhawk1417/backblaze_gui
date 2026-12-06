# T016 — Copy / move / rename + multi-object fan-out

- **Status:** `in-progress` — slice 1 landed (see below)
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

## Landed

### Slice 1 — engine CopyMove jobs + facade + bridge endpoints (2026-12-06, `92aa95c`)

Code: `crates/app-core/src/engine/*` (job/executor/core/checkpoint/recovery/history), `engine_surface.rs`, `transport.rs`, `crates/bridge/src/api/transfer_surface.rs` + FRB regen, harness `t016` capture verb + 5 fixtures.

**Laws landed this slice (all test-pinned in `engine/tests.rs`):**

1. **CopyMove is a two-leg LOOPING engine job** — `JobSpec::CopyMove { source_file_id, source_file_name, dest_file_name, delete_source, expected_sha1, expected_bytes }`. `JobKind::Copy/Move` derive from `delete_source` (no separate variants). The engine settles non-multipart jobs after ONE op — CopyMove now loops like multipart and settles only when the loader says exhausted. (The settle-after-one-op path would have silently turned every move into a copy — caught by test, fixed.)
2. **The delete leg stages ONLY after the copy receipt is absorbed** (`CopyMoveProgress { copied, deleted }` gates `load_op`). A `Deleted` receipt before `copied` fails loud (contract bug). Without the `deleted` flag the loader re-staged the delete forever — caught by test, fixed.
3. **Recovery ALWAYS restarts at the copy** — recovered CopyMove shells rehydrate with a fresh `CopyMoveProgress` (restart-at-copy): re-copying accumulates ONE extra version, the benign direction. **Data-loss toward MORE copies, never fewer** (D5 accumulation law).
4. **Copy receipts verify when comparable** — the sha1 `none` law (parts-assembled sources) maps to `None`; the size gate compares only when `expected_bytes` is cache-listed. Verify never invents.
5. **Bytes ride the small-op ABSOLUTE law** — `record_progress` SETS (`bytes_done = value`), so a re-copy retry cannot double-count; the exhausted-stream resync takes `max(plan_total, absorbed)` so an absent `expected_bytes` never clobbers the receipt length back to 0.
6. **History/ledger keys for copies/moves name the DESTINATION** (`copy_move` kind, dest key + no local path — server-side op, no payload).
7. **Facade verbs respect the freshness cache**: ids come from T014 cache rows; a copy/move of a non-cached key fails loud (`Plan` error, "browse the folder first"). Rename accumulates (source version KEPT — the old name keeps its history). Overwrite into an existing destination name accumulates a version (D5) — the confirm layer owns that language, surface-don't-hide.
8. **Folder move = T015 batch fan-out** (`BatchKind::DirectoryMove`): one CopyMove child per cached row under the prefix; partial failure stays structural; `retry_batch_failed` requeues only failed children (T015 law, reused unchanged).

**D5 live captures (RAW, scratch bucket, self-cleaned — fixtures locked in `crates/harness/fixtures/`):**

- `copy_file_success` — receipt echoes the DESTINATION name byte-exact (unicode `源.txt` survives v4 JSON), real `contentSha1`, full FileInfo family.
- `copy_file_same_name_second_version` — overwrite-by-copy = 200 + NEW version (accumulation, never silent replacement) — the confirm-dialog ground truth.
- `copy_file_bad_source` — 400 `bad_request`, message carries the echoed bad id; post-capture scrub redacts the embedded bucket id (documented in the fixture note).
- `copy_file_accumulation_versions_list` — version rows show copies as `action:"upload"` while the receipt says `"copy"` — the app's version walk keys on names+rows, never receipt-vs-row parity.
- `delete_file_version` — receipt is `{fileId, fileName}` only.

Contract evidence: `docs/contract_b2_behaviour.md` b2_copy_file/b2_delete_file_version sections. TODO(t016-slice-2): >5 GB copy through `b2_copy_part` (doc-sourced only tonight).

**Suites:** app-core lib **133 passed** (`--skip keyring`; 128 baseline + 5 new CopyMove tests), bridge **16** (`--skip vault_status`), flutter analyze clean, flutter **34**, clippy+fmt clean.

### Remaining (later slices)

- [ ] Slice 2: >5 GB copy via `b2_copy_part` (live capture + engine path). Implementation buildable offline; the live leg needs one synthetic ~5.2 GB upload — parked as an overnight wired-connection run (weak link makes 55+ part uploads miserable).
- [ ] Slice 3: kill-test verification for interrupted folder moves (checkpoint → restart → end-state audit).
- [ ] UI slice: copy/move/rename verbs + confirm dialog with version-accumulation language (needs the user's design pass — parked; spec to be pre-drafted so the pass is review-and-decide).
- [x] **Cache-drop law DECIDED (user, 2026-12-06) — option A, UI-owned re-list; landed same day (+2 gate tests).** The cache is browse-owned: the engine NEVER writes `object_cache` rows at settle; completed moves/renames (and T028's future deletes) leave §12's freshness walk to reconcile. The stale-verb window is closed by the enqueue gate instead: `cached_row_for` requires the bucket freshness stamp in-window ([`browse::listing_is_fresh`], same `LISTING_TTL` law as the folder view) — stale/never-walked refuses loud ("listing is stale … browse the folder again, then retry"). Seeding a destination row from copy receipts was REJECTED (a row the walk never saw violates the stamp-from-real-listing law; receipts can't fill content_type/upload_timestamp honestly). T017 verbs are immune by construction — restore/unhide/perm-delete walk the LIVE version stack, never this cache. Option 2/4 (engine writes cache) revisit ONLY if the UI slice can't guarantee re-listing after completion.
