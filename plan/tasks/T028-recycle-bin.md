# T028 — Recycle bin: trash mode, timed server-side purge, restore

- **Status:** `in-progress — s1–s4 LANDED (2026-12-08)` — s1 typed lifecycle rules on update/get + **wire law LIVE** (`29282fb`: b2_get_bucket retired server-side — one-bucket read rides list_buckets+bucketId; lifecycle roundtrip proven live, contract doc updated), s2 trash walker + data layer + writeBuckets capability helper, s3 composite `JobSpec::TrashMove` engine job + delete/restore/empty verbs (engine `35abcb5`, bridge `48ec786`), s4 trash page + connection toggle + verb swap (`2de4185`, locks `d729ca2`). Remaining: restore-trust + timing live legs — both ARMED 2026-12-07 UTC: restore leg auto-reruns when the daily download cap resets (it 403'd mid-copy after the T015 verify drained the cap — cap-interaction contract line landed); the timing fixture arms right after it and an 8 h scheduled observer captures hide→purge flips (≈-timing law), landing close-out docs itself.
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md) (walk/cache machinery), [T016](T016-copy-move-rename.md) (CopyMove = the delete AND restore verb), [T017](T017-version-history-restore.md) (capability gate law + versions-walk pattern), [T007](T007-client-auth-session-core-calls.md). Settings surface rides app-level config now; [T025](T025-editions-capabilities-config.md) (editions) may later own the default per edition — cross-link, not a blocker.

## Goal

A recycle bin the user opts into via a settings flag: "delete" parks the file in trash with a server-side timer; the user can restore at any point before the timer runs out; trash empties itself with no app scheduler. A plain "delete for real" path exists too (recycle-off users never accumulate pending deletes).

## Approach — LOCKED: architecture B (trash-prefix trash)

All the moving parts already exist as landed primitives; T028 is wiring + the bucket-config leg.

1. **Delete (recycle on) → T016 CopyMove**: copy `<key>` → `trash/<key>`, then delete the original (`delete_source = true`). Byte laws (unicode names, sha1 verify, restart-at-copy recovery) all inherited unchanged.
2. **The timer → per-bucket lifecycle rule on the trash prefix**: `{ fileNamePrefix: "trash/", daysFromUploadingToHiding: 1, daysFromHidingToDeleting: N }` via `b2_update_bucket`'s `lifecycleRules` param. B2 auto-hides trash copies ~1 day after they arrive, then purges ~N days later — **server-side, no scheduler in the app**. NOTE: our b2-client `update_bucket` is v0 (bucket_type only) — slice 1 extends it and adds the rule read (`b2_get_bucket`).
3. **Restore → T016 CopyMove back**: `trash/<key>` → `<key>`. The trash copy is left behind and lets its own timer purge it (it lives under the rule's prefix, so it can't haunt anything).
4. **Trash view → versions-walk under `trash/`**: T017's walk generalized from exact-key to prefix. Auto-hidden trash copies arrive as `delete_marker: true` rows (T017 slice 1 law: hide markers are DATA) — the view renders them honestly.
5. **Permanent delete / empty trash → T017 slice 3** (all-versions fan-out, confirm-heavy, names the exact thing destroyed; the storage-won estimate is real here).
6. **Settings + capability law**: global recycle-bin toggle, applied per bucket (rules are bucket-level). Managing a rule needs the **`writeBuckets` capability** — without it the app must refuse LOUD, not silently pretend: fall back to read-only (observe the rule at profile refresh; UI says the rule is "managed in the web console"; the bucket still reads as recycle-on/off from the observed rule). Recycle-off buckets: trash verbs hidden (behavior-gate law, T017 slice-1 refusal pattern).

## Rejected — architecture A (hide-marker trash)

Delete = `b2_hide_file`; restore = delete the marker (instant, free, zero extra storage — seductive). **Fatal catch:** the only timer that fits is a bucket-wide `daysFromHidingToDeleting` rule, and B2 *automatically hides every version replaced by an upload* — so that rule silently prunes ordinary version stacks N days after each overwrite. That breaks the **D5 accumulation law** (T016's confirm-dialog ground truth: versions persist) everywhere, not just in trash. It also makes the trash view expensive: names listings exclude hidden files, so finding markers = bucket-wide versions walks. Rejected 2026-12-06 (user).

## Trade-offs of B (surfaced, never hidden)

- ~2× storage for the window: a trash copy is a full copy. The UI says so at delete-confirm.
- **Original version history is lost on trash entry** — trash holds the current content only; the delete leg removes the original stack. Visible and honest; emptying trash is what makes it permanent.
- One copy op per delete/restore — slower than a mark, and it can fail like any copy (retry/recovery rides the engine's existing paths).
- **Purge timing is approximate**: B2 evaluates lifecycle periodically (can lag ~a day). The UI deadline says "≈", never "guaranteed"; restoring near the deadline is at the user's acknowledged risk.
- Object-Lock/retention-protected files are exempt from lifecycle purge (contract-doc line owed when slice 1 lands).

## Live-verification debt (BEFORE restore is trusted)

- [ ] `b2_copy_file` of a HIDDEN version (the auto-hidden trash copy) — must restore late windows; pin a capture in the contract doc. **Leg written (`examples/trash_restore_live.rs`) and ARMED 2026-12-07 UTC: first run hit `403 download_cap_exceeded` mid-copy (the 5.5 GB T015 byte-verify exhausted the account's daily download cap — a REAL cap-interaction finding, contract line landed); the waiter loop (`crates/harness/trash_leg_loop.sh`, pid in `var/run/20261208/trash-legs/loop.pid`) probes the cap every 30 min and reruns the leg on the first 200.**
- [ ] Lifecycle rule roundtrip: set `lifecycleRules` on a scratch bucket via `b2_update_bucket`, read back via `b2_get_bucket`, clear it — capture-once fixtures.
- [ ] Confirm the auto-hide-after-1-day behavior on the trash prefix and the actual purge lag, and that restore-before-purge needs no un-hide. **Timing fixture armed once the cap resets (`examples/trash_timing_live.rs arm` — tries hide@0 FIRST so B2's minimum verdict is captured; then a 256 B probe under `t028-timing/`); the read-only `check` reports fresh `[upload]` / hidden `[hide,upload]` / purged `[]` with UTC ages. A scheduled observer wakes every 8 h, logs stages to `var/run/20261208/trash-legs/timing-observations.log`, and lands the close-out docs + deletes itself when PURGED is captured (self-cancels after 96 h either way).**

## Done-conditions

- [ ] Rule set/clear under capability; honest loud refusal (read-only fallback) without `writeBuckets`
- [ ] Delete → parked in `trash/` → trash view lists it (incl. auto-hidden rows)
- [ ] Restore returns byte-exact content (sha1-verified, T016 integrity law)
- [ ] Live expiry purge captured once; contract doc carries the ≈-timing + Object-Lock-exemption lines
- [ ] Recycle-off: trash verbs hidden; "delete for real" = T017 slice-3 permanent delete

## Slices

1. b2-client: `lifecycleRules` on `update_bucket` + rule read on `get_bucket` + live fixtures (the verification debt above rides here).
2. app-core: trash walker (prefix versions-walk) + trash data layer + connection-capability plumbing for rule management.
3. Verbs: delete-to-trash / restore / empty-trash riding T016 CopyMove + the recycle settings gate.
4. UI: settings toggle + trash page — waits for the user design pass.

- Slice-4 UI placeholder note (2026-12-07, user): while slices 1–3 build, a place-holder is
  allowed — a DISABLED Settings row "Recycle bin — coming soon" (no fake actions, no empty
  trash rail destination). Real UI waits for the slice-4 design pass.

## Slice-4 UI design DRAFT (2026-12-08 — locks on user answers; grounded in the landed shell)

Shell today: 4 rail destinations (Connection/Storage/Transfers/Diagnostics); verbs = popover
menu over rows (T016); dialogs = informative two-step family (T016 4b); version rows ride
row-expansion (T017 concept A). Bridge verbs landed and waiting: `list_trash`,
`enqueue_delete_to_trash`, `enqueue_restore_from_trash`, `enqueue_empty_trash` (frontend not
consuming yet; enqueue verbs currently answer "disabled in this build").

1. **Trash placement — LOCKED (user 2026-12-08): 5th rail destination** ("Trash", icon `delete_outline`)
   — reachable globally like Transfers; bucket picker mirrors Storage's.
   - Rows: name, size, "trashed ≈ <date>" from the newest version's upload ts + the rule's
     purge window, honest `≈`; self-hidden trash copies render a "hidden marker" chip (T017
     law: hide markers are DATA, restore still works — proven live).
   - Truncation honesty: when `truncated`, a caption "…first 500 shown — empty trash still
     deletes everything" (perm-delete engine re-freezes the FULL plan server-side).
   - Verbs: row → **Restore** (default), **Permanently delete…**; header → **Empty trash…**.
     Restore = two-leg copy back, engine-tracked (shows on Transfers like any job). Perm-delete
     + Empty = T017 two-step typed-word confirms (word = item key / bucket name), naming the
     exact thing destroyed + storage-won estimate.
   - Empty state: one-line law — "Trash purges itself ~N days after each item arrives; times are ≈, not guaranteed."
2. **Recycle toggle — LOCKED (user 2026-12-08): Connection page**, bucket-rows context — bucket
   settings bind on a connection basis (room for future per-bucket settings family). Row gains
   "Recycle bin — deletes move to trash, purged by B2 after ~N days" toggle: ON/OFF =
   `b2_update_bucket` trash-prefix rule via the landed slices. Without `writeBuckets`:
   switch disables loud with "managed in the web console" + observed-rule state still drives
   verb gating (read-only fallback already specced in slice 1).
3. **Delete-verb swap law — LOCKED (user 2026-12-08)** — recycle-ON bucket: file-row verb becomes "Move to
   trash…" (default delete) with confirm dialog naming the key + "a full copy is parked until ≈
   <date>; storage doubles during the window" (trade-offs surfaced, never hidden);
   "Permanently delete…" remains as the second, danger-styled verb. Recycle-OFF bucket: verbs
   unchanged (permanent delete only). Gate NEVER silent either way (writeFiles capability + recycle state).
4. **Purge timing format — LOCKED (user 2026-12-08): heads-up and non-invasive** —
   relative-then-absolute ("purges ≈ in 3 days — Dec 12"); near-deadline restore (< 1 rule-day)
   shows an acknowledge-once risk line ("the purge can land before the copy finishes — restoring
   now is at your own risk").

**Design LOCKED 2026-12-08** — all four laws user-approved; toggle placement changed from the
storage-header draft: bucket settings live on the CONNECTION page (per-connection binding).

**Frontend surfaces (files):** `pages/trash_page.dart` (new), Connection-page per-bucket recycle
toggle, `verb_menu.dart` gains recycle-aware verb sets, `verb_dialogs.dart` gains trash confirms,
`app_state.dart` consumes `listTrash` + 3 enqueue verbs; widget tests on the trash page + dialog
laws, mirroring `verb_dialogs_test.dart` patterns. Placeholder Settings row dies with this slice.

## Slice 4 — LANDED (2026-12-08, `2de4185`)

All four locked laws implemented, offline-tested, no silent gates:

- **`pages/trash_page.dart`** (new, 5th rail destination, icon `delete_outline`): live walk per
  bucket pick (default = storage-selected bucket), honest row line
  "trashed ≈ <ts> · purges ≈ <date> · <size> · N copies" (+ "hidden marker" on hide rows),
  `trashPurgeDate` = trashed ts + 1 hide + 7 purge ≈ 8 days (≈ never comes off). Truncation
  caption "First N shown — the walk hit its page cap. Empty trash refuses to run on a half-seen
  trash" + Empty disabled on truncated walks. Row verbs: Restore (single confirm, "nothing
  older is ever dropped", "restoring never deletes") / Permanently delete… (T017 two-step on
  the `trash/<key>` key). Header Empty trash… two-step with typed bucket name word.
- **Connection page recycle card** (user lock: bucket settings bind per-connection): per-bucket
  SwitchListTile; OFF sentence "OFF — deletes remove permanently, no trash copy", ON sentence
  names the ≈ days-after-hiding purge; `setRecycle` fires then re-lists buckets (observed
  truth, never a remembered flip); errors ride `recycleError` loud. Without `writeBuckets`:
  switch disabled + "managed in the web console — this key can read the rule but not change it".
- **Delete-verb swap** (`verb_menu.dart`): `recycleOn` param = observed rule of the current
  bucket; ON → "Move to trash…"(default) + "Permanently delete…"(danger); OFF → T017 set
  unchanged. Storage routing: move-to-trash pre-walks versions for the honest head bytes,
  purge date = now + window.
- **`verb_dialogs.dart`**: `showTypedWordConfirm` generalizes the T013 typed law (button dead
  until exact match). Move-to-trash: step-1 names the parked copy, purge end, storage doubling
  and the "original (whole version history) is removed at job time" fact; step-2 word = the
  key. Restore: single step (copy tier). Empty: step-1 count/bytes, step-2 word = bucket name.
- **`app_state.dart`**: `deleteKeyToTrash`/`restoreFromTrash`/`emptyTrash` enqueue wrappers
  (engine null → "engine is not attached"), `setRecycle` + `recycleDaysOf` (observed truth),
  `loadTrash` (fresh walk each call) + `trashLoading/trashTruncated/trashPagesWalked/trashError`.

Rust additions in the same commit: `recycle_window_days/observed_recycle_days/next_lifecycle_rules`
(lifecycle preserves non-trash rules), `connection.get_bucket` via `b2_list_buckets`+bucketId
(`b2_get_bucket` retired), bridge `BucketDto.recycle_days/can_write_buckets` + loud refuse verb.

Tests: `trash_flow_test.dart` 12 (verb swap, typed confirms, truncation law, connection card,
purge date). Suites: flutter 84/84 · app-core 187 · bridge 18 · b2-client 50 · clippy 0 · fmt clean.

Polish items from the deferred paragraph — **LANDED `0035c0a` (2026-12-08):**
- **Relative purge window** (`util/format.dart: relativePurgeWindow/purgeDaysAway/trashPurgeDateTime`):
  trash rows and dialogs now read "≈ in 3 days — Dec 12" / "≈ today — Dec 9" / "≈ any moment
  now — Dec 14" (overdue); the absolute date lives on only inside the typed-confirm step-2
  sentence. The ≈ stays: the purge clock is server-side timing.
- **Near-deadline restore acknowledge**: when the copy's purge lands within 2 days (overdue
  counts), Restore's FilledButton stays dead until the "I know this copy purges soon"
  checkbox is ticked; the urgency line renders in the error color. Acknowledge is per-dialog,
  no typed gate.
