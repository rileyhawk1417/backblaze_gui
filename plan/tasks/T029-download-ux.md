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
