# T017 — Version history, restore, permanent delete

- **Status:** `in-progress` — slices 1+3 landed (+ slice-2 verb backend); UI panel + confirm dialogs wait for the user design pass
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md), [T007](T007-client-auth-session-core-calls.md) — version listing + delete-version calls

## Goal

Users view historical versions, restore previous ones, and permanently delete where authorized — semantics per the D5 verification (plan §9 advanced list).

## Approach

- Version list per key (paged; hide-marker rows handled per T004).
- **Restore semantics from the T004 verdict:** restore = copy-into-place + explicit decision whether the newer version is kept or deleted (D5 point 4 — decide in-task per contract, surface to user).
- Permanent delete: capability-gated (`AppCapabilities.version_management`), confirm-heavy UX, shows storage-won estimate.
- All destructive ops name the exact thing being destroyed in human terms (§1).

## Done-conditions

- [ ] Version list/restore/permanent-delete verified against real bucket including re-listing truth
- [ ] Restore behavior matches the recorded D5 verdict exactly (contract-checked, not re-invented)
- [ ] Capability gate proven: disabled capability hides + backend refuses

## Landed

### Slice 1 — per-key version history, live walk + bridge surface (2026-12-06, `cd3c5bc`)

Code: `crates/app-core/src/versions.rs` (+ offline seam tests), `connection.rs` `list_file_versions` facade over b2-client's existing `b2_list_file_versions`, `crates/bridge/src/api/versions_surface.rs` + FRB regen (`listFileVersions` on the handle).

**Decisions + laws (test-pinned in `versions/tests.rs`):**

1. **LIVE walk per key — no versions cache** (slice-1 decision): version stacks change with every upload/copy/delete, so the T014 freshness/TTL machinery is deliberately not reused. A cached-versions treatment stays a design-pass question, not a slice-1 assumption.
2. **The group walk law**: b2 sorts rows by name, versions of one name contiguous (newest first). Walk with `prefix = <key>` + `start_file_name = <key>`; the walk starts AT the group and **the first row whose name differs ends it** — the prefix filter is NOT an exact-name filter (`photo.jpg.bak` follows `photo.jpg` and must never join its history). Sibling pages are never consumed; an absent-but-prefixed key yields an empty listing, not an error.
3. **Hide markers are DATA in version history**: a row `action:"hide"` is the name's current delete marker — it survives, flagged `delete_marker: true` (the browse view's hide filter does NOT apply here). Large-file `start` rows survive too; `action` stays verbatim (`upload`/`hide`/`start`) — the panel renders it, never guesses.
4. **Wire order preserved, never re-sorted** — newest-first within the group is remote truth the UI shows as-is.
5. **Honest truncation** reuses the T014 law (`MAX_WALK_PAGES` × `PAGE_SIZE = 50×1000`, `truncated: true` mid-group, never silently partial).
6. **Capability gate**: a build with `version_management` off gets a LOUD backend refusal, not an empty listing (T017 hide+refuse condition; destructive slices re-use the gate).
7. **Names law intact**: `key` verbatim (restore/delete truth), `display_name` mapped leaf, display-side only.
8. **Error taxonomy single-sourced**: the T014 `browse_error_to_bridge` mapper is now the one rebuild for both surfaces (Listing+status → B2, status-less → Transport/InvalidResponse, Db → Local).

Suites: app-core lib **139 passed** (`--skip keyring`; 133 + 6 new versions tests), bridge **16** (`--skip vault_status`), flutter analyze clean + **34**, clippy+fmt clean.

### Slice 2 (verb backend) + Slice 3 — restore/unhide + permanent delete as engine jobs (2026-12-06, `74e2779`)

Code: `engine/job.rs` (`DeleteTarget`, `JobSpec::DeleteVersions`, `JobKind::PermDelete`), `engine/core.rs` absorb arm + crash-window tolerance, `engine/checkpoint.rs` `PersistedDelete` shell, `engine/recovery.rs` + `history.rs`, `engine/tests.rs` perm-delete suite, `versions.rs` + tests (typed decision fns), `engine_surface.rs` (`versions_walk` + three verbs), `bridge/api/transfer_surface.rs` (3 gated endpoints) + FRB regen.

**Decisions + laws (test-pinned):**

1. **Frozen-plan law**: `DeleteVersions` targets freeze at enqueue from a COMPLETE versions walk (`perm_delete_targets`); truncated walks refuse loud (a partial plan would be a silent half-delete and re-running would delete more than the UI showed); empty walks refuse loud. The engine never re-walks.
2. **Receipt pins the victim** (`OpReceipt::Deleted { file_id }`): absorb only validates against the FIRST non-absorbed target — double, late, or foreign ids are loud contract bugs. Hide markers ride along (leaving one keeps the name hidden forever); markers count 0 bytes.
3. **Irreversibility law**: recovery resumes at the first non-absorbed target (absorb-shell replay), never restart-from-scratch — re-deleting is not idempotent-safe, unlike CopyMove's benign re-copy. No cleanup op for delete jobs; cancel/pause settle with exactly the absorbed work (an in-flight delete absorbs honestly, then the tail never stages).
4. **Crash-window tolerance**: ONLY an exact b2 code `not_found` on the staged target is absorbed honestly (absorb + persist + continue — the version already vanished since the walk); every other error takes the normal retry/fail path. An absorbed target is never re-issued.
5. **Bytes honesty**: `bytes_total` = frozen plan sum (markers 0); absorbs accumulate; Done normalizes `bytes_done` to the plan total; history row: `local_path "" `, digest `"none"` (content-less op). Ledger kind `perm_delete`; checkpoint `delete` field additive under serde default (payload_version stays 1).
6. **Restore = pure copy-into-place** (D5 accumulation law; the drop-newer idea REJECTED as data loss — deleting the previous head would destroy content, not restore): `enqueue_restore_version` rides CopyMove with `delete_source: false`, sha1+bytes pinned from the LIVE row; `b2_copy_file` ceiling = 5 GB DECIMAL (`MAX_COPY_FILE_BYTES`), >5 GB refuses loud pointing at the T016 slice-2 large-object path; markers/`start` rows and unknown ids refuse loud (typed `RestoreReject` sentences).
7. **Unhide = delete the newest marker** (`unhide_file`): the name's newest row must BE its hide marker (`UnhideReject` otherwise); the receipt must echo the marker id; older versions/deletions untouched. Restore-a-deleted-file is this verb, not a copy.
8. **All three verbs capability-gated** (`version_management` off = loud refusal) and walk from the LIVE stack over the engine-owned session (the same group walk laws as the panel endpoint).

Suites: app-core lib **148** (+5 versions pins, +4 engine perm-delete tests), bridge **16**, flutter **34**, clippy+fmt clean.

### Remaining (later slices)

- [x] Slice 2 (verb backend) — restore + unhide ride the landed verbs; the keep/drop choice is REMOVED by decision (accumulate-only, law 6 above) — no delete leg on restore, ever. UI row verbs wait for the design pass.
- [x] Slice 3 — permanent delete as a real engine job (frozen complete walk, marker-aware, crash-window tolerant, resumable). Storage-won estimate + confirm-heavy UX belong to the UI slice.
- [ ] Real-bucket verification incl. re-listing truth (done-condition 1) — one live pass with captures if a law needs pinning (restore head re-list, unhide listing, perm-delete name gone).
- [ ] UI versions panel + restore/unhide/perm-delete verbs + confirm dialogs — waits for the user design pass (rows, delete-marker rendering, truncated banner, destructive-language law §1).



## UI slice — DESIGN DECISIONS LOCKED with a POC gate (2026-12-07 morning, user pass)

- **Entry:** "Version history…" in the row popover menu — agreed.
- **POC GATE (user call):** the dialog-sheet form is approved as DIRECTION ONLY — a
  proof-of-concept gets built and EYEBALLED first (Flutter dialog lists can get cramped /
  iffy). The POC prototypes BOTH concepts the user named: (a) tap a version row → it opens
  a drop-down/expansion of that version's info list; (b) the info moves to a RIGHT-HAND
  section rendered as a list. Full slice build waits on the user's pick.
- **Restore wording:** verb says "restore this file version" (straightforward).
- **Restore conflicts — answered by law 6 (accumulate-only):** restore NEVER overrides
  anything; it copies the target content in as a NEW version (the drop-newer idea was
  rejected as data loss when slice 2 landed). The dialog must say so honestly: it names the
  CURRENT HEAD (date+size) and states it survives. PROPOSAL (user veto at build): if the
  walk shows the target content == current head content (sha1 match), confirm is DISABLED
  with "This version is already the current version — restoring would add a byte-identical
  copy."
- **Unhide wording:** "removes the hide marker — this version becomes visible again."
- **Permanent delete (all-versions + single-key rows):** TWO-STEP confirm naming the exact
  key, the version count, and the storage-won estimate (real bytes back). NOTE: the user
  agreed to two-step but their message trailed off mid-sentence ("however …") — open to
  refinement at the POC review.
- **Capability + honesty laws:** all verbs capability-gated loud (T017 slice-1 law, never
  silently hidden), truncated-walk banner reuses the T014 law, hidden versions render
  honestly (NOT erased from the story).
- Row "Permanently delete…" on storage rows (T016 remainder) shares this exact dialog
  component.

### POC LANDED — CONCEPT A PICKED (2026-12-07, live eyeball pass)

- The POC (`frontend/lib/poc/version_history_poc.dart`, 7 offline widget tests, flutter
  suite 61 total green, analyze clean) rendered BOTH concepts from one synthetic data
  set: (A) tap a version row → inline drop-down expansion carrying that version's info
  list + its verbs; (B) rows left, selected version's info in a right-hand section.
- **USER PICK: CONCEPT A (row-expansion)** — "row expansion is alright honestly so
  concept A is fine" (2026-12-07, pass on the built Linux binary with real windows).
- Real-dialog density check passed: row content inside a real `showDialog` (640 wide,
  scrollable body) reads clean — the crammed-list worry did not materialize at 640;
  the perm-delete two-step, restore confirm, unhide, and disabled-restore (sha1 == head)
  demos carried the locked wording verbatim.
- **A2 perm-delete refinement: none needed this pass** — the two-step default shown in
  the POC (exact key, version count, storage-won bytes, NO-undo / NO-copy line) is the
  user-eyeballed baseline; finer wording rides a later pass only if it bothers them.
- **Full UI slice scope (now UNBLOCKED):** wire this exact content to versions_surface —
  live group walk, capability gate, honest hidden rows, verbs wired to the landed engine
  verbs, entry from the row popover ("Version history…"), perm-delete dialog shared with
  T016 storage rows. Concept B code stays in the POC file as reference until the slice
  lands, then gets dropped.

### UI FULL SLICE LANDED (2026-12-07→08 night) — CONCEPT A PRODUCTION (83a6d7c/bf38894)

- **Production widget:** `frontend/lib/widgets/version_history.dart` —
  `VersionHistoryOps{onRestore, onUnhide, onDeleteKeyPermanently}` injected (offline
  family tests); `showVersionHistoryDialog` = standard AlertDialog shell (620 wide,
  rows area capped via `listMaxHeight`); `VersionHistoryContent` public + embeddable
  (`dialogContext: null`); concept-A row expansion (VersionRowCard inline details);
  honest markers (strikethrough + `hidden` pill); `WalkTruncationBanner`; perm-delete
  footer + shared `showPermDeleteConfirm` (the SAME two-step the storage-row verb
  uses); header sums stored bytes via prettyBytes.
- **State:** listFileVersions (null + 'no connection to list version history against'
  on no-conn; BridgeError→describeError) / restoreVersion→enqueueRestoreVersion /
  unhideVersion→unhideFile / deleteKeyPermanently→enqueueDeleteKeyPermanently; all
  null-guard engine/conn, finally notifyListeners.
- **Menu/page:** file rows gain Version history… + Permanently delete… (folder rows
  stay fan-out only); row perm-delete = live walk first (frozen plan = honest
  count/bytes, slice-3 law).
- **Tests:** 8 component + 2 storage-page integration (menu→live walk→restore capture;
  perm-delete walk→two-step) + menu five-verb check; suite 71 green, analyze clean.
- **Laws banked:** test imports `package:backblaze_gui/…`; fakes `implements
  VersionHistoryOps` with getter overrides (never extends); FilledButton factory
  subclasses need `find.bySubtype<FilledButton>()`; dialog flows pin a large
  `tester.view` (viewport law); step-2 dialog opens from the OUTER context; reuse
  `prettyTimestampMs()`/`prettyBytes()` from util/format.dart (never duplicate).
- **POC disposition:** concept-A path superseded by production; POC file kept until
  the POC-drop commit (user sign-off pending) — concept B code dies with it.

## Live verification (2026-12-08 morning, Tier B)

- [x] Done-condition 1 proven on the REAL bucket (`ae7848…`): `examples/versions_live.rs`
  round-trips the production walk seam — 2 versions upload → `list_versions_for_key` head-first
  truth → `restore_target` head-copy rides `b2_copy_file` and STACKS (re-list: 3 rows, copy is
  head, both originals stay) → hide marker walks as a row → `unhide_target` deletes exactly the
  marker → `perm_delete_targets` plan deletes all 3 → re-walk lists ZERO. Scratch `t017-live/`
  swept both sides ("ROUND-TRIP COMPLETE"). Commit `50ac996` (test(t017)).
