# T016 — Copy / move / rename + multi-object fan-out

- **Status:** `in-progress` — slices 1–3 landed (engine path is done); UI slice DESIGN LOCKED (2026-12-06, see below), 4a+4b+4c LANDED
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

Contract evidence: `docs/contract_b2_behaviour.md` b2_copy_file/b2_delete_file_version sections. >5 GB copy landed as slice 2 (below).

**Suites:** app-core lib **133 passed** (`--skip keyring`; 128 baseline + 5 new CopyMove tests), bridge **16** (`--skip vault_status`), flutter analyze clean, flutter **34**, clippy+fmt clean.

### Slice 2 — >5 GB sliced server-side copies (`b2_copy_part`) (2026-12-06, offline build)

Code: `crates/b2-client/src/types/large_file.rs` (`CopyPartRequest`) + `large_files.rs` (`B2Session::copy_part`), `crates/app-core/src/engine/*` (`JobSpec::CopyLarge`, `TransferOp::CopyPart`, 4-stage loader, checkpoint flag, recovery ledger), `engine_surface.rs` (`copy_spec_from_row` routing), `history.rs`.

**Laws landed this slice (all test-pinned):**

1. **CopyLarge is a 4-stage looping engine job** — `JobSpec::CopyLarge { source_file_id, source_file_name, dest_file_name, content_type, delete_source, plan: Arc<[PartSlice]>, expected_bytes }`. Load order: `StartLargeFile` (destination; content type/content fixed HERE) → `CopyPart` for the first non-absorbed slice → `FinishLargeFile` (server-echo sha1s, plan order) → `DeleteFile` for moves, gated on `large.finished`. **A delete staged before the finish is data-loss ordering** — the loader gate makes it unrepresentable.
2. **Resume at the FIRST NON-ABSORBED SLICE** (NOT restart-at-copy — a re-`StartLargeFile` would re-copy every completed part). Multipart progress rides the same `record.large` ledger as uploads; the loader finds the first slice missing from `large.completed`.
3. **The move-leg flag rides `CheckpointPayload.copy_large`** (`PersistedCopyLarge { deleted }`) — NOT the CopyMove container. Crash-window coverage is pinned three ways: kill after the finish → resume **at the delete leg only** (no re-copy, no re-finish); kill after the delete's own persist → resume at **nothing** (never re-delete a moved source); kill mid-copy → resume at the next part, delete still last.
4. **Absorb-time durability extends to CopyLarge** — the incremental persist gate (`UploadLarge | DeleteVersions | CopyLarge`) persists after EVERY absorbed receipt: part receipts, the finish, and the delete flag are each crash-durable.
5. **Integrity verifies only when comparable** — part receipts are SERVER ECHOES for bytes the engine never held; the finish checks order + duplicates + `total_bytes == plan total`, never digests. A `Copied` receipt settling a sliced copy job fails loud (one-call receipt cannot settle a sliced copy).
6. **Routing law (`copy_spec_from_row`)** — `content_length ≤ 5_000_000_000` (DECIMAL ceiling, exactly-at rides) → one-call `CopyMove`; above → `CopyLarge` with the recommended part size clamped `min(rec, 5 GB)` BEFORE planning (every slice ≤ ceiling by construction; `TooSmall` therefore impossible for >ceiling sources). A sub-minimum recommended size refuses loud at enqueue (Plan error) — no invented slice sizes.
7. **History vs ledger keys** — the settled history row names the DESTINATION (`remote_key`/`local_path` = dest name, byte total = plan sum, kind `copy_large`); the LEDGER row keeps the working-state SOURCE key (interrupt rows lean on it), parts columns ride the plan.
8. **Orphan-sweep ownership** — a `copy_large` Paused shell's destination file id is SPARED by `recovery_reconcile` (the half-filled copy must not be swept by its own engine); un-owned unfinished files still cancel.
9. **v4 doc facts baked (2026-12-06)** — request `{sourceFileId, largeFileId, partNumber, range?}` (the field is `largeFileId`, NOT `destinationFileId`); the wire range is the INCLUSIVE header form `bytes=<start>-<end>` (`offset + len - 1`, pinned at the serde boundary); responses re-use `UploadPartReceipt`; there is NO numeric part-size cap (partNumber ≤ 10000 is the only wired limit); error mapping: `400 source_too_large`, `416 range_not_satisfiable`; encryption inherits from the destination large file.
10. **Directory moves fan out through the same router** — one auth snapshot feeds every child's `copy_spec_from_row`; an oversized child is still a MOVE (delete rides the finish) and fails the WHOLE fan-out loud when its plan is impossible (no half-batch landings).

**Suites:** app-core 167 (`--skip keyring`, +17 vs slice 1), bridge 16 (`--skip vault_status`), b2-client 48+18 (+2 serde pins), flutter 34, clippy 0 warnings, fmt clean.

**Parked:** the LIVE leg (one synthetic ~5.2 GB upload → copy → kill/resume proof against real B2) needs a wired connection — scheduled as an overnight run; doc-sourced facts above carry the implementation until then.

### Slice 3 — persisted kill-window batch registry (2026-12-06, `57d3da0`)

The folder verbs were kill-blind between "children claimed" and "children settled": the registry
lived only in RAM, so a `SIGKILL` stranded claimed-but-unfinished children with no grouping to
repair from. Slice 3 persists the grouping itself.

**Laws (each pinned by a test):**

1. **Plan-then-fire, register-last** — directory verbs enqueue EVERY child first, then persist the
   grouping (`transfer_batches`: batch_id, kind token, name, root, key_prefix, children =
   `[(job_id, PersistedSpec JSON)]`). A register persist failure fails loud AND cancels every child
   of the half-batch — an orphaned grouping is worse than no grouping.
2. **Kind tokens are stable strings** (`directory_upload` / `directory_download` / `directory_move`)
   — Display labels may be reworded, tokens never. Unknown token at boot fails loud and DROPS the
   batch (never guessed against); an unreadable child spec is dropped loud too.
3. **Boot repair** — every persisted child is examined at boot: kept if LIVE (recovered ledger
   shell) or SETTLED (history row, `has_history`), otherwise re-enqueued as a fresh job from the
   PERSISTED spec. The gap class the engine audit found — a child killed queued-but-unclaimed — is
   closed here (its initial ledger shell makes the ENGINE-durable case; the registry owns the
   pre-persist instant and the grouping itself).
4. **Fresh-id ceiling rides BOTH maps** — fresh enqueues mint above max(live ledger ids, settled
   history max). History rows are keyed by job_id; a minted id colliding with a settled row would
   upsert over it. `max_seen_job_id` is best-effort (broken db → ledger ceiling only).
   Registry batch ids continue above the max persisted row id.
5. **Deterministic engine kill audit** (`killed_folder_move_lands_each_child_exactly_once_or_repeats_safely`)
   — 6/6 green. The kill window holds TWO durable shells (c2 absorbed-copy + c3 initial) and ONE
   settled history row (c1); recovery returns shells `ResumedAsPaused` under the SAME ids; the
   resumed CopyMove restarts AT the copy (copy ran exactly once again, delete exactly once, never
   re-deleted); the end state is one settled history row per child. The kill-window settle tail
   (history write + ledger clear racing the budget handoff) is a SAFE window.
6. **Test-infrastructure law** — a facade recover boot MUST use the db-backed checkpoint sink
   (`DbCheckpoints`): `MemoryCheckpoints` scans nothing, which is the very gap the registry exists
   to close.

**Suites:** app-core 171 (+4, `--skip keyring`), bridge 16 (`--skip vault_status`), flutter 34,
clippy clean, fmt clean.

**Parked:** the LIVE leg (synthetic ~5.2 GB kill/resume proof against real B2) rides the
overnight wired run. UI slice: design locked same day (below); implementation next.

### UI slice — design locked (2026-12-06, user pass on mockups v1 + v2)

The engine/facade/bridge surface is complete (slices 1–3); the UI is pure presentation over it.
Seven decisions, all locked by the user:

1. **Verb home = floating Popover, not an inline menu** — row height NEVER changes; a kebab
   (appears on hover; right-click also opens) anchors an OverlayPortal menu (Copy… / Move… /
   Rename… / separator / Permanently delete…) that escapes the row box and closes on outside
   click. Same trigger works for file and folder rows.
2. **Folder navigation = breadcrumb drill-down on the Storage page** (slice 4a). The page today
   is a flat names-and-sizes list; T014's `list_folder(prefix)` already walks prefixes — this is
   Flutter-only work.
3. **Destination = an explicit dialog section**, not a separate picker: bucket › clickable
   breadcrumb chips + free-typed final segment (typing a new name lands in a new folder — B2 keys
   are prefixes; no mkdir exists or is needed). **Same-bucket only** — cross-bucket copy is an
   engine fact (CopyMove spec carries one bucket) and stays out.
4. **Tiering: ONE informative dialog for copy AND move — no two-step, no typed confirm.** The
   T013 destructive tier stays reserved for whole-connection forget. Move keeps the
   source-version-removal sentence ("…then the current version under photos/ is removed; older
   versions of the source name stay in its version list") — visible fact, not a scary gate.
5. **Collision handling (the move/rename block):** pre-flighted against the freshness-scoped
   destination listing; amber card names each clashing file; options = **Auto-rename to
   `name (1).ext` (default ON)** or **Pick another folder…**. Copy's dialog keeps the collision
   card too (a same-name copy still adds a version) but is otherwise minimal: "A new version of
   X is created at dest. Nothing is modified at the source." Honest-race footnote on all variants:
   a name appearing between check and landing safely becomes an extra version (D5 accumulation
   law is the safety net — no overwrite path exists to get wrong).
6. **Rename = the move dialog** (same informative tier): destination pre-filled to the current
   folder, plus the "the old name keeps its version history" line; collision block still applies.
7. **Batch rows = short by default, verbose on demand.** Collapsed: status pill + aggregate bar
   + one counts line ("13 of 20 files moved · 2 waiting · 1 failed") + footer (Pause/Resume,
   Cancel, View more). Expanded ("View more" in place): live per-child rows — name, stage, **percent**
   from engine progress ("copying · slice 4 of 9 · 44%"; queued = waiting; failed = sentence),
   sorted running → waiting → failed, scroll-capped, "13 done above ▴" roll + **Retry failed…**
   (T015 law, already wired at the bridge). Relaunch after an app death shows interrupted batches
   resumable (slice-3 registry reading).

**Multi-select PARKED** until single-file verbs work; the picker mechanism (checkboxes vs tile
taps) is decided then too.

**Implementation order (each lands two-commit style): **4a LANDED** (drill-down + popover) → **4b LANDED** (dialog family — collision pre-flight via the quiet-walk
loader; the freshness-gate refusal rides `listFolderQuiet`'s engine error and surfaces in the pane banner) →
**4c** batch rows on Transfers. Facade note for 4b: auto-rename
mints non-colliding child dest names at enqueue time — a facade/planner concern, not engine.
Per-child percent for 4c rides existing engine progress events; batch aggregates ride
`batch_snapshots`.

**4b — LANDED (2026-12-06, `bb6689b`).** The dialog family: Copy/Move/Rename are LIVE
(value-returning popover verbs — an enabled tap pops the menu; Permanently delete still sits
disabled for the later two-step-confirm slice). ONE informative dialog per verb at the row's
destination composer (bucket crumb › folder chips › typed segment = new folder), preflighted
offline via `listFolderQuiet` (browse state is only ever mutated by `openFolder`). The collision
card names clashing dest files with auto-rename DEFAULT ON and leaf minting `name (n).ext` that
counts past already-present "(1)" files (facade/UI concern at enqueue time — a collision at
landing time still just accumulates); copy keeps the card but drops the amber block ("Nothing
is modified at the source."), move/rename carry the source-removal sentence + the honest-race
footnote; rename prefills the leaf and says "the old name keeps its version history". Folder
moves/copies ride the new `enqueue_directory_fanout` (DirectoryCopy BatchKind; `delete_source`
only on the move leg; per-child leaf renames override plan minting; plan-then-fire preserved)
plus `batch_child_snapshots` (engine → DTO → Dart) parked for 4c. Plans route via storage_page
to `state.enqueueCopyFile`/`enqueueMoveFile`/`enqueueRenameFile`/`enqueueCopyDirectory`/
`enqueueMoveDirectory`; engine failures surface in the pane's engineError banner. Tests: 3
engine fan-out tests (6× deterministic), 8 dialog widget tests, popover flow routed
end-to-end offline — flutter 47 green, analyze clean, app-core 174 (`--skip keyring`), bridge 16.

**4c — LANDED (2026-12-06).** Batch rows on the Transfers page, per decision 7: `app_state`
mirrors `batches`/`batchChildren` at attach/resync (cleared on detach/disconnect) and its
pause/resume/cancel/retryFailed verbs refresh the batch shell so the pill moves before events
land. `transfers_page` partitions children OUT of the standalone job-card list; `_BatchCard`
renders the collapsed shell — status pill, aggregate bytes bar, one counts line ("- failed · -
done · - files · bytes") — with row controls, and expands to live per-child rows straight from
`state.jobs` (freshest wins), sorted running → pausing/paused → queued/cancelling → failed, each
stage line "verb · N%", done children folded behind "N done above", non-done scroll-capped at 8
+ "… and N more". Retry failed… routes `retryBatchFailed(batchId)` (T015: only failed children
of THIS batch); interrupted batches resurface on relaunch because the boot registry seeds the
engine batch map — Resume is the same row control. Offline widget tests: 7 in
`transfers_batch_test.dart` (shell, order/percent/done-folder, no leakage into flat cards,
done form, verb routing, retry routing, cap) — flutter 54 green, analyze clean, app-core 174
(`--skip keyring`), bridge 17, fmt/clippy clean.

**4a — LANDED.** Storage's files pane is now the folder browser over T014's `list_folder`:
breadcrumb chips (bucket = first crumb), folder rows drill by join, the truncation honesty
banner renders, refresh force-walks. Row verb menu = floating Popover (row size NEVER changes;
transparent-but-tappable space-holding kebab; right-click opens the same menu; outside tap
closes); all four verbs rendered DISABLED until 4b wires the dialogs. AppState grew the browse
layer (`browsePrefix`/`browseListing`, `openFolder` trusting the walk's normalized prefix; the
flat names listing stays for the download-form sha1 lookup). 5 new widget tests
(storage_page_test.dart): drill navigation, honesty banner, forceRefresh, the popover law — row
rect identical with menu open — disabled verbs never close the menu, folder rows share the trigger.

### Remaining (later slices)

- [x] Slice 2 (engine path): >5 GB copy via `b2_copy_part` — LANDED offline (2026-12-06): 4-stage `CopyLarge` jobs, resume-at-first-non-absorbed-slice, delete-flag persistence, ceiling routing + clamp. **Live leg parked** (one synthetic ~5.2 GB upload → copy → kill/resume proof against real B2; scheduled for an overnight wired run).
- [x] Slice 3: kill-test verification for interrupted folder moves — LANDED (2026-12-06, `57d3da0`): persisted `transfer_batches` registry + plan-then-fire enqueue + boot repair (keep live/settled, re-enqueue the rest) + id-minting ceiling across ledger AND history + deterministic kill audit. **UI slice still parked** (needs the design pass).
- [ ] UI slice: copy/move/rename verbs + confirm dialog with version-accumulation language — **DESIGN LOCKED (user, 2026-12-06)**: popover verb menu, breadcrumb drill-down (4a), informative single dialogs for copy/move/rename with collision auto-rename (4b), short/verbose batch rows with per-child percent (4c). Multi-select parked until single-file works. **4a + 4b + 4c LANDED**.
Perm-delete row verb (disabled today) — DECIDED 2026-12-07: shares the T017 UI slice's
perm-delete dialog component verbatim (that task carries the design; see its 2026-12-07
POC-gate section).
- [x] **Cache-drop law DECIDED (user, 2026-12-06) — option A, UI-owned re-list; landed same day (+2 gate tests).** The cache is browse-owned: the engine NEVER writes `object_cache` rows at settle; completed moves/renames (and T028's future deletes) leave §12's freshness walk to reconcile. The stale-verb window is closed by the enqueue gate instead: `cached_row_for` requires the bucket freshness stamp in-window ([`browse::listing_is_fresh`], same `LISTING_TTL` law as the folder view) — stale/never-walked refuses loud ("listing is stale … browse the folder again, then retry"). Seeding a destination row from copy receipts was REJECTED (a row the walk never saw violates the stamp-from-real-listing law; receipts can't fill content_type/upload_timestamp honestly). T017 verbs are immune by construction — restore/unhide/perm-delete walk the LIVE version stack, never this cache. Option 2/4 (engine writes cache) revisit ONLY if the UI slice can't guarantee re-listing after completion.

### LIVE-LEG FINDING (Leg W, 2026-12-07→08 night) — registry repair: view shrinks, registry holds

- PASS A phase0: SIGKILL mid-flight captured per law — ledger persisted the big job
  (`big-source.bin`, `parts_sent=2`, receipts for parts 1+2, `finished=false`) with 3
  small children already Done; registry row written. KILL-ARMED-DIR + ledger print in
  `var/run/20261207/copy-leg/logs/a-phase0.log`.
- phase1 (recover=true boot): `batch_snapshots` = 1 batch ✓ and
  `transfer_batches.children` JSON holds **all 5 children** (verified in db-a) ✓ —
  persistence intact. BUT `batch_child_snapshots` returned only **1** child
  (`copy_live.rs:432` assert, expected 5) → leg stopped.
- **Root cause:** `engine_surface.rs:1290 batch_child_snapshots` does
  `filter_map(|child| self.inner.snapshot(*child))` — children without in-memory job
  snapshots vanish from the VIEW. Recovered process rehydrates snapshots only for
  ledger-persisted jobs (the in-flight big one); the 4 Done children are gone from the
  jobs view, so the filter_map drops them. Registry persists; the view silently shrinks.
- **Fix shape (morning):** recover() should rehydrate ALL persisted children from
  `transfer_batches.children` specs — Done children as Done snapshots, pending/partial
  as recoverable — so the view obeys the slice-3 law ("settled stay Done, the rest
  re-enqueue, nothing silently shrinks"). `resume_batch` then counts honestly.
- Secondary: the leg script's exit sweep showed `SWEEP ledger=[]` — it read a DB other
  than db-a (sweep mode ran without the leg XDG_DATA_HOME or against engine(false)).
  Verify the ledger path when re-running.
