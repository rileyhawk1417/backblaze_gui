# T029 — Download UX skeleton: destination + dedupe gate

- **Status:** slice 1 LANDED (`4a76765`, 2026-12-08); slice 2 LANDED (`0035c0a`, 2026-12-08).
  Slices 3–4 not started. Design CONFIRMED 2026-12-08 (user answered all three open questions;
  #5 refined: skip-identical = size + sha1 always, every size).
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T010](T010-transfer-engine-core.md) (Download spec + sha1 integrity, landed), [T012](T012-bridge-surface-app-shell.md) (bridge enqueue_download, landed), [T015](T015-transfer-ux-directory-transfers.md) (drop-enqueue rides picker seams, landed), [T025](T025-editions-capabilities-config.md) (settings/config surface), [T014](T014-browse-ui-cache-rules.md) (browse rows carry size/sha1 for the dedupe check).

## Goal

A download UX people can trust: pick a destination (single file or many), know what happens
when a file with the same name already exists there — explicitly, per the user's own setting —
and never overwrite silently. Multi-file downloads (directory fetch) ride the same answers.

## Landed primitives this builds on (no new engine work for those)

- `JobSpec::Download { destination: Option<PathBuf>, expected_sha1, .. }` — the engine
  verifies sha1 FIRST, persists only after integrity passes (a failed write fails loud).
- Bridge `enqueue_download` (single) + `enqueue_download_directory` (fan-out children).
- T015 drop-to-enqueue rides the same picker seams as the browse verbs.

## APPROACH — LOCKED: settings gate + per-download override

**The question:** "When I already have this file" — a settings gate with a default, plus a
per-download override selector. **NEVER a silent baked-in default.**

1. **Settings gate (global default)**, three modes:
   - **Ask** (default) — every collision opens a decision dialog at ENQUEUE time (never
     mid-transfer: a download whose destination question is unanswered must not hold an
     engine slot or stream bytes).
   - **Skip identical** — only a byte-identical existing file counts as "already have it".
     Identity = same size AND matching sha1 — **ALWAYS, every file size** (user law 2026-12-08:
     "small files skip-identical must never rely on size only — 2 MB near-duplicates would pile
     up as `name (N).txt` without the collision guard"). B2 listings carry `contentSha1` for
     every non-hidden version, so only the LOCAL file is hashed: < 100 MB is instant (a 2 MB
     hash is milliseconds), larger files show an honest "comparing local copy…" moment sized
     to the file (sha1 ~hundreds of MB/s); the decision dialog labels what was compared.
     A same-name DIFFERENT file is a NEW question ("name.txt exists with different content — save as
     name (1).txt / overwrite / cancel"), never auto-skipped.
   - **Always save-as-new** — never overwrite: colliding names get the next free
     `name (N).ext`; the transfer view names the chosen target honestly.
2. **Per-download override** — the download confirm (single + directory) carries a
   selector defaulting to the global gate's mode; choosing here overrides for THIS
   download only and never writes the global setting.
3. **Directory downloads** resolve the collision per-child at enqueue planning (the
   engine surface plans frozen children — T016 directory law): Ask collapses to one
   dialog listing colliding names with per-name choices + apply-to-all; Skip-identical
   and Always-save-as-new are computed per child from listings.
4. **Overwrite is a REAL overwate**: with Ask, choosing "Overwrite" names the exact file
   being replaced (path + its size/sha1 when known). The engine needs no new verbs —
   overwrite = same destination path, the write lands after integrity; the only new law
   is that overwrite is never the SILENT outcome of any mode.
5. **Never hold the gate mid-flight**: skip/ask/save-as-new decisions happen at enqueue
   (frozen plan) or per-child plan time; a resumed engine job keeps its frozen
   destination (T011 shell) — the gate never re-asks on resume.

## Open questions (user owns)

~~All three ANSWERED 2026-12-08 (user confirms defaults, #5 refined):~~
- ~~Skip-identical hashing~~ → **size + sha1 ALWAYS** (no size-only band; see law above).
- Directory override selector: one selector on the directory confirm; collisions still list
  per-child when Ask is chosen. **CONFIRMED.**
- Destination policy: remember-last, details ride the T014 settings surface. **CONFIRMED.**

## Slices (proposal — user to confirm/renumber)

1. Settings gate plumbing (mode field in config + Settings UI row + bridge/app-state
   plumbing; Ask default) — small.
2. Single-file download dialog: destination + override selector + the three collision
   behaviors for single files; enqueue-time Ask dialog. Engine unchanged.
3. Directory download planning: per-child collision resolution (Ask = one aggregate
   dialog w/ apply-to-all), save-as-new numbering, skip-identical checks; children
   enqueue with frozen final paths (T016 directory law).
4. Transfers view honesty: skipped children settle as Completed-skipped-orphan? —
   DECISION owed: skipped children should NOT appear as jobs at all (the plan dropped
   them before enqueue) vs. appear as one settled row each with "skipped (identical)".
   Proposal: a directory Summary chip shows "N skipped (already had them)" — no rows.

## Done-conditions

- [ ] No mode can overwrite silently; overwrite appears only as an explicit choice in Ask.
- [ ] Skip-identical never skips a different file; the mismatch path opens the question.
- [ ] Save-as-new names are collision-free and shown before enqueue (frozen plan).
- [ ] Directory Ask = one dialog (not N), apply-to-all works, per-name overrides stick.
- [ ] Cancel at the gate leaves zero engine jobs, zero local writes.

## Slice 1 — LANDED (2026-12-08, `4a76765`)

The settings gate plumbing, per the confirmed design:

- `app-core/config.rs`: `DownloadCollision` (Ask / SkipIdentical / SaveAsNew) + db-backed
  read/write in the `preferences` table (`download.collision_mode`). Unknown or missing
  stored values resolve to ASK — the one default that never skips or overwrites silently.
- `bridge/config_surface.rs`: `get/set_download_collision` over the shared db (D1-clean:
  bridge never names rusqlite; open failures cross as `BridgeError::Local`).
- Flutter: a **Downloads** card on the Connection page (global app setting next to the
  per-connection recycle card) — SegmentedButton Ask / Skip identical / Save as new, the
  current mode's sentence ("decision dialog when you enqueue" / "same size AND content
  hash… a same-name different file still asks" / "name (N).ext — never overwrites"),
  loud errors and a Retry control when the read came up empty (no fake selection ever).
  Writes take the observed-truth path: persist → re-read → the read-back decides what shows.
- `AppState.loadDownloadCollision/setDownloadCollision`: config reads never throw into the
  shell — any failure lands loud in `configError`.

Tests: app-core config 4 (default-as-ask, roundtrip, unknown→ask, parse table); widget
`download_gate_test.dart` 4 (read-back truth, save-as-new sentence, honest failed read with
retry, failed write leaves observed truth + loud error). Baselines: flutter 88/88 ·
app-core 191 · bridge 18 · b2-client 50 · clippy 0 · fmt clean.

## Slice 2 — LANDED (2026-12-08, `0035c0a`)

The single-file download dialog + enqueue-time collision gate, per the confirmed design:

- `frontend/lib/widgets/download_dialogs.dart`: `showDownloadConfirm` (opened from the
  storage row popover's new **Download…** verb) — destination TextField + folder picker,
  per-download override SegmentedButton defaulting to the global gate, and the
  "Lands as …" mint preview when the name will be renumbered.
- **Gate at enqueue time** (never mid-flight; cancel = zero engine jobs, zero local
  writes): skip-identical compares size AND sha1 at every size — files below 4 MiB are
  hashed synchronously (a read faster than the dialog could matter; widget tests stay
  honest too), larger files stream under the "Comparing local copy…" overlay. A same-name
  DIFFERENT file opens the question naming the exact file + sha1 prefixes; save-as-new
  mints `name (N).ext` (visible before enqueue, frozen) as the job display name;
  overwrite names the exact file it replaces.
- Destination remembers-last (`download.last_destination`, generic `get/set_config` on
  the bridge over the `preferences` table) persists ONLY after a successful enqueue;
  failed enqueues stay open with the loud error inline. The override never writes the
  global card.
- `AppState.downloadDir/setDownloadDir/loadDownloadDir` (failures land loud in
  `configError`, never block).

Tests: `download_confirm_test.dart` 10 (plain enqueue + remember-after-success, prefill,
skip-identical identical → zero enqueues, differing content → question, ask → overwrite
names the exact file, save-as-new direct mint without hashing, cancel → zero writes,
override never writes the global card, failed enqueue stays open, `nextFreeName`/`joinPath`).
Baselines: flutter +98 · app-core 191 (timing-flaky under background-copy load; clean on
settled rerun) · bridge 18 · b2-client 50 · clippy 0 · fmt clean.

Deferred to slice 3/4: directory planning (per-child resolution, apply-to-all) and the
Transfers-view skipped-children decision.

## Slice 3 — LANDED (2026-12-08, `7e0bc50`)

The planned directory download: folder rows gain **Download folder…** (popover verb, s3
scope), the dialog plans per child, and the enqueue takes a decision per key:

- **Engine** (`crates/app-core/src/engine_surface.rs`): `preview_download_directory`
  maps the cached subtree through the SAME mirror walk the enqueue uses (shared
  `mirror_rel` numbering — the preview rels ARE the written rels; sanitize-collision
  test proves `a_b.txt` → `a_b-1.txt` in-order). `enqueue_download_directory_planned`
  takes `decisions: HashMap<key, DirectoryChildAction>` — Download/Skip/SaveAsNew/
  Overwrite; every walked key must carry a decision or the plan refuses loud ("the
  folder view changed while you were deciding… Reopen the dialog", no jobs, no batch).
  Skipped children enqueue nothing, write nothing, register no job row — the skipped
  count rides the batch name ("N skipped (already had them)"). Save-as-new re-mints
  ENGINE-side via `next_free_dest` (`stem (N).ext`, dot-at-0 respected) frozen at the
  enqueue; the minted rel joins the walk's taken set so a literal `"a (1).txt"` key can
  never land on a minted path; the job display name is the minted LOCAL name. All-skips
  → `batch_id: None`. Legacy `enqueue_download_directory` delegates with `decisions:
  None` (never asks, empty-cache refusal kept).
- **Bridge** (`transfer_surface.rs`): `DirectoryDownloadPreviewDto` (children with
  rel_path/fileId/contentLength→BigInt/sha1), `DirectoryChildActionDto` + decisions
  vec → map, `EnqueuedDirectoryDownloadDto` (`batchId: BigInt?`).
- **Flutter**: `AppState.previewDownloadDirectory/enqueueDownloadDirectoryPlanned`
  (BridgeError → loud engineError); the dialog `showDirectoryDownloadConfirm` gets the
  preview injected by the page (engine errors surface in the page banner first);
  destination remember-last fires only after a successful enqueue; gate = the global
  Downloads card mapped (ask/skipIdentical/saveAsNew; overwrite has no card value) with
  per-row pre-answers in ask mode that NEVER hash and never write the global card;
  identity still size+sha1 at every size (<4 MiB sync), a same-name DIFFERENT file is
  always a NEW per-child question (skip/overwrite/save-as-new answers, Cancel closes
  with zero jobs); >50 rows show an honesty line and the gate decides the tail too.
- **Verb** (`RowVerb.downloadDirectory`, "Download folder…", folder rows only).

Tests: engine_surface 5 new (skip+batch-name, undecided-key loud refusal leaves no
batch, save-as-new mint frozen at enqueue `a (2).txt`, all-skip `batch_id: None`,
preview mirrors rels with `-1` numbering); `download_directory_confirm_test.dart` 10
(plain enqueue + remember-last, empty-destination disabled, empty-preview honest copy,
save-as-new display-only mint, skip-identical size+sha1, pre-answer no-hash no-popup,
question dialog save-as-new, cancel = zero enqueues+writes, overwrite gate, 52-children
honesty line); storage_page folder-popover verb assert. Baselines: flutter **+108** ·
app-core **196** · bridge 18 · b2-client 50 · clippy 0 (pre-existing harness warnings
untouched) · fmt clean · analyzer clean.

Deferred to slice 4: the Transfers-view skipped-children presentation decision (batch
name already carries the count).

## Slice 4 — LANDED (2026-12-08, `994ecd0`)

The Transfers-view skipped-children decision, made: **the skip names itself, per
child, in the expanded batch card**. The count rides the batch name (s3 law kept);
expanded, a skipped section appears under the children rows:

- "**N skipped — nothing was downloaded for these (already in the destination)**" +
  one row per skip: the rel path (the same one the dialog showed and the engine
  would have written) + the would-have-landed size. Same visibility cap law as
  children rows: 8 rows, the tail counted honestly ("… and N more skipped").
- Engine (`engine_surface.rs` + `engine/batch.rs`): the walk collects each skipped
  child as `SkippedChild { rel_path, content_length }`; `register_batch` takes the
  list; `BatchSnapshot` derives it verbatim. Boot rebuilds it from the ledger —
  durable, never live-only. Every other batch kind carries an empty list.
- Persistence: migration step 5 (`ALTER TABLE transfer_batches ADD COLUMN skipped
  TEXT NOT NULL DEFAULT '[]'`; down = `DROP COLUMN`), `BatchRecord.skipped`
  serialized `(rel_path, content_length)` JSON, upsert/list parse loud.
- Bridge: `BatchSnapshotDto.skipped` -> `BatchSkippedChildDto { rel_path,
  content_length: BigInt }` (FRB regen).
- Tests: engine `planned_download_skipped_children_ride_the_batch_record` (live
  snapshot == ledger row == boot-rehydrated view); Transfers `planned download
  names its skipped children when expanded` (collapsed shows nothing extra,
  expanded shows header + rows + 8-cap tail).

**T029 complete (s1–s4).** Baselines after s4: flutter **+109** · app-core **197** ·
bridge 18 · b2-client 50 · clippy 0 · fmt clean · analyzer clean.
