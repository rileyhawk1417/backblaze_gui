# backblaze-gui — Work Plan

Working loop: **read this index → pick the highest-priority task whose dependencies are all completed → read that task's file → do the work → update the task's Status here.** Detail lives in task files; this index is the status board and lookup.

**Plan created:** 2026-11-23. **Checkpoint 2026-11-29:** spike track **done** (T001–T003, D3 locked); T004 under way (v4 reference pulled, batch-1 captures banked — *not yet committed*); storage track (T006–T009) is next. Repo: 3 crates + Flutter + scratch harness (`crates/harness`, coaching-mode), ~26 commits.

Status legend: `not-started` / `in-progress` / `done` / `superseded`.

---

## Sources (read, don't copy)

- [over_view_plan.md](../docs/over_view_plan.md) — original brief: vision, stacks, phases 0–7, §15 principles, §16 risks
- [plan_review_01.md](../docs/plan_review_01.md) — review rounds 1–2: decisions D1–D7, D2.a Android do-not-lose list, capture-once testing strategy
- [research_01_syncthing_android_hosting.md](../docs/research_01_syncthing_android_hosting.md) — verified Syncthing-Android hosting model (feeds D2/T022)

## Decisions that shape the tasks

| ID | Decision (detail in review doc) | Task(s) most affected |
|---|---|---|
| D1 | Native-only from-scratch B2 client, workspace-internal crate, capture-once testing, extraction acknowledged | T004, T007, T008, T027 |
| D2 | Transfer engine = core-as-a-service + durable resume (hostable with no UI alive) | T010, T011, T022, T024 |
| D2.a | Android do-not-lose list (panic containment, supervisor, resume-under-panic, null-intent start, orphan cleanup, battery UX, FGS types) | T022, T024 |
| D3 | FRB v2 **locked** (2.13.0 pin law, repo-local codegen) — decided from desktop spike; escape-hatch criteria recorded; Android re-validation rides T022 | T003, T022 |
| D4 | Linux credentials: keyring + passphrase-encrypted fallback | T009 |
| D5 | B2 semantics verification list (deletes, copy, overwrites, restore, hide markers) | T004, T016, T017 |
| D6 | Capabilities plumbing day one; edition split deferred | T001, T025 |
| D7 | Android distribution = direct APK sideload, no Play Store | T026 |

## Milestones & tasks

### M0 — Phase 0: validation & scaffolding

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T001](tasks/T001-workspace-and-app-scaffolding.md) | Workspace & app scaffolding | **done** 2026-11-29 | — |
| [T002](tasks/T002-ffi-spike-desktop.md) | FFI spike, desktop (FRB v2 streaming + boundary panic answer) | **done** 2026-11-29 | T001 |
| [T003](tasks/T003-ffi-spike-android-and-d3-decision.md) | D3 decision from desktop evidence (Android spike → T022 prep) | **done** 2026-11-29 | T002 |
| [T004](tasks/T004-live-validation-campaign.md) | Live validation campaign → behavior contract + locked fixtures | **folded 2026-12-04** (user call — contract doc v0 + batch-1/2 fixtures landed `49a78a9`/`506240f`; remaining TODO(t004) live-captures ride their consuming slices per the task's fold map: 401/429/checksum → M3 (T007/T008), authorize + bad-bucket → T013, Range/dl-token → T019, dup-bucket → T016, header set → T014/T015 if surfaced; upload-URL reuse moot by the T010 fresh-URL law). Capture-once law stands for anything a slice needs live-evidenced; contract doc keeps gaining per-slice live lines | T001 |
| [T005](tasks/T005-doc-sync-fold-decisions.md) | Doc sync: fold agreed decisions back into `over_view_plan.md` | **done** (2026-11-29, E1–E15) | — |

### M1 — Phase 1: storage foundation

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T006](tasks/T006-local-db-foundation.md) | Local DB foundation (schema, migrations, no-plaintext rule) | in-progress — **gate review passed 2026-12-05 night** (user verdict: flew through cf78e2b, approve continuation) (landed 2026-12-02, all gates green — rusqlite 0.37 bundled, 3-step user_version migrations up+down tested, no-secret column-sweep proof; **review guidance sent 2026-12-03** = schema+migrations, no-secret byte-sweep test, repository surface, commit pair `cf78e2b`+`6216a0a`; rusqlite (not diesel) confirmed as the layer) | T001 |
| [T007](tasks/T007-client-auth-session-core-calls.md) | B2 client: auth/session + core object calls (fixture-mocked) | **done** (slices 1–5 landed + gate-reviewed pass 2026-12-02; T028 user-owned decode suite remains open) | T001, T004 |
| [T008](tasks/T008-client-multipart-large-files.md) | B2 client: multipart large files + checksum policy | **done** (slices 1–2 + live >100MB; gate-reviewed pass 2026-12-02) | T007 |
| [T009](tasks/T009-credential-vault.md) | Credential vault per D4 | in-progress (landed 2026-12-02 `41d63b6` — `SecretVault` (keyring primary, live-proven; argon2id+chacha20poly1305 file fallback; NullVault = loose); degraded carrier consumed by T012-s3 UI (landed 2026-12-03); restore seam over DB rows + vault secrets; byte-level no-secret-into-DB test; gates green — **gate review passed 2026-12-03**; rusqlite-vs-diesel question on T006 settled in-chat: rusqlite stays) | T006 |

### M2 — Phase 2: transfer engine

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T010](tasks/T010-transfer-engine-core.md) | Transfer engine core (jobs, concurrency budgets, events, retry) | in-progress (slices 1–4 done — slice 4 = transfer history landed `9e75464`: engine-side sink trait + db-row sink over the new process-wide SharedDb, download specs carry bucket_id, rows only on final settle states, requeue re-records per run with db upsert last-wins; engine core complete, **T011 unblocked**; one live-keyring suite run deferred — idle desktop locked the ring) | T007, T008 |
| [T011](tasks/T011-durable-checkpoints-resume.md) | Durable checkpoints + resume across process death | **landed — all 3 slices** (s1 `5f12636`: CheckpointSink seam + serde shell, pre-op persist, settle-clears-both-rows, recovery scan → Paused/no-run interrupt; s2 2026-12-04: per-bucket lazy-attach reconcile — scan parks, `attach_session` sweeps via fresh-session `ListUnfinishedFiles`, dead-claim Paused→Failed loud, orphans best-effort cancel, b2-client walk law; **s3 2026-12-04: kill-test harness + LIVE proof** — `kill_live` example + `kill_test.sh` runner, SIGKILL parked-Paused at a part boundary with receipts durable, recover/resume/reconcile/byte-exact-verify all live on a throwaway `XDG_DATA_HOME` db, interrupt-loud + orphan sweep + dead-claim passes green; contract doc carries the large-file download `contentSha1 "none"` law). Resume UI = T012 deferred tail; Windows/Android death variants = T022 | T010, T006 |

### M3 — Phase 3: Flutter integration (desktop)

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T012](tasks/T012-bridge-surface-app-shell.md) | Bridge surface completion + app shell | **landed — all 4 slices** (s1 DTO/data surface; s2 engine attach live + events + hot-restart proof + picker follow-up; s3 vault wiring live-proven; **s4 Windows dev build 2026-12-03** — win11 VM via git-pull route, build+launch green per [docs/build-windows.md](../docs/build-windows.md), runtime smoke rides T013+; s2/s3 gate reviews passed). Deferred: degraded-vault live proof; T011 resume UI follow-up | T003; T011 deferred to a slice |
| [T013](tasks/T013-connection-management-ux.md) | Connection management UX | **done — all slices + degraded-vault LIVE-PROVEN 2026-12-08** (`1ed2d54` forget seam; `fbc6115` row verb menu + dialogs; `f48f576` add/edit form + scope card; 2026-12-05 night: forget-detach hang ROOT-CAUSED — idle SSE `watch_engine_events` cancel deadlock — fixed in `app_state.dart` fire-and-forget cancel + loud `vaultBusy` guard, live-detach repro verified fixed on-device; `c190df8` examples/vault_live.rs proves the D4 carriers on a real dead bus — dbus is process-cached, fresh subprocesses only). Remaining: S3 live gate rerun with the keyring unlocked (user owns the unlock) | T012, T009, T006 |
| [T014](tasks/T014-browse-ui-cache-rules.md) | Browse UI + cache/freshness rules + filename↔key mapping | **done — slice 1 data layer + slice 2 UI landed** (cache-serve/freshness walk + prefix folders `…`-collapsed; page controls 200/page + single-line rows `5053293`/`5b99467`) | T012, T007, T006 |
| [T015](tasks/T015-transfer-ux-directory-transfers.md) | Transfer UX + directory up/down + error presentation | **landed — slice 1 engine fan-out + completion slice** (Active/History chips + durable history read + drop-to-enqueue `af43018`/`ab792f3`); multi-GB live e2e = the Tier-B big copy grinding to completion (PID 312834) | T014, T011 |

### M4 — Phase 4: full file management (desktop)

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T016](tasks/T016-copy-move-rename.md) | Copy / move / rename + multi-object fan-out | **done — engine + UI all landed**: slices 1+2+3 (92aa95c, df7e80a, 57d3da0), UI 4a/4b/4c (drill-down+popover, verb dialogs, batch rows on Transfers), cache-drop freshness gate; Leg W finding (batch view shrinks to 1) FIXED `838a875` — recovering boots adopt settled children from persisted spec + history outcome, live phase1-rerun passes (kids=5, DIR-RESUMED) | T014, T007 |
| [T017](tasks/T017-version-history-restore.md) | Version history, restore, permanent delete | **done — backend + production UI + LIVE verification 2026-12-08** (slices 1+2+3 `cd3c5bc`/`74e2779`; UI on storage page `83a6d7c`/`bf38894`, concept A row-expansion; live round trip `50ac996` examples/versions_live.rs — walk/restore-stacks/marker-rides-history/perm-delete-everything all proven on the real bucket). POC-drop commit awaits user sign-off | T014, T007 |
| [T018](tasks/T018-search.md) | Search (three-tier semantics) | not-started | T006, T014 |
| [T019](tasks/T019-sharing-links.md) | Sharing links | not-started | T007, T014 |
| [T020](tasks/T020-quota-usage-display.md) | Quota / usage display | not-started | T007, T014 |
| [T021](tasks/T021-previews-thumbnails.md) | Previews / thumbnails (stretch) | not-started | T014, T011 |
| [T028](tasks/T028-recycle-bin.md) | Recycle bin (trash mode, timed server-side purge, restore) | slices 1–3 **landed 2026-12-08** (s1 typed lifecycle `6e36267`/`3572456`, s2 walker+capability `5f837b7`, s3 TrashMove engine `35abcb5` + bridge verbs `48ec786`) + **s1 wire law LIVE** (`29282fb`: b2_get_bucket RETIRED server-side — one-bucket read rides list_buckets+bucketId; lifecycle round trip proven live, contract doc updated); slice-4 UI awaits design pass | T014, T016, T017 |
| [T029](tasks/T029-download-ux.md) | Download UX (destination + dedupe settings gate) | s1–s3 **done**: gate config + Downloads card (`4a76765`), single-file dialog + enqueue-time collision gate + trash polish (`0035c0a`), planned directory download — preview + per-child enqueue gate (`7e0bc50`); s4 transfers-skipped decision remains | T010, T012, T015, T014, T025 |

### M5 — Phase 5: Android

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T022](tasks/T022-android-service-host.md) | Android service host + D2.a runtime requirements | not-started | T003, T011, T012 |
| [T023](tasks/T023-android-mobile-ui.md) | Android mobile UI (SAF, transfers-first views) | not-started | T022, T015 |
| [T024](tasks/T024-android-device-test-matrix.md) | Android kill/resume device test matrix | not-started | T022, T023 |

### M6 — Phase 6: editions & distribution

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T025](tasks/T025-editions-capabilities-config.md) | Capabilities config + Personal/Family edition switch (deferred per D6) | not-started | T013 |
| [T026](tasks/T026-packaging-distribution.md) | Packaging & distribution (direct APK, Windows, Linux) | not-started | T015, T024 |

### M7 — Phase 7: CLI (future)

| ID | Task | Status | Depends on |
|---|---|---|---|
| [T027](tasks/T027-cli-consumer.md) | CLI consumer of the core (second consumer → extraction trigger) | not-started | T010, T025 |

## Critical path & effort guide

- **Ready now:** T001 (blocks everything), T005 (doc sync, any time).
- **Two parallel tracks:** *spike track* T001 → T002 → T003 (locks D3) and *storage track* T001 → T004 → T007 → T008 → T010 → T011. They meet at T012.
- **Desktop MVP ≈ T001…T015** (est. ~2 weeks with AI-heavy implementation); **full three-platform ≈ through T026** (est. 4.5–6 weeks; Android adds ~1.5–2 weeks incl. device loops). Non-binding — the hard floor is device-test wall-clock, not code volume.

## Minor-gap → task mapping

| Gap (from review doc) | Lands in |
|---|---|
| Search scope/freshness | T018 |
| Filename ↔ object-key mapping (reversible, NFC, Windows-illegal chars) | T014 (+ schema in T006) |
| Quota/usage display | T020 |
| Error taxonomy (core-defined codes) | T007 (definition), T015 (presentation) |
| Thumbnails strategy | T021 |
| Packaging reality (D7 resolved Android; Windows/Linux open) | T026 |
| Per-connection concurrency budgets | T010 |
| Retry/throttle policy per API | T007, T008 |
| D5 semantics verification | T004 (verify) + T016/T017 (implement) |

## Open questions

1. ~~**Sequencing:** desktop-first vs waiting for Android~~ **RESOLVED 2026-11-23 (user): platform order Linux → Windows → Android.** T001 closes Linux-only; Windows dev-build leg parked at T012 (phase-2 gate, user's VM); Android = last, M5 tasks unchanged in position, T003's Android spike folded into T022 prep. The one Flutter project still targets all three platforms — this order governs build/verification effort only.
2. ~~**D3 tool choice**~~ **RESOLVED 2026-11-23: FRB v2 locked from desktop spike evidence (T003, on T002 evidence).** Pin law: codegen 2.13.0 == rust crate == pubspec; codegen repo-local. Escape-hatch criteria (build-chain failure, persistent runtime defect, traced size/startup constraint) written into plan_review_01 §D3. Android re-validation is a T022 prep rider; Kotlin→Rust is JNI+`extern "C"` regardless.
3. ~~**Credential secret model**~~ **RESOLVED 2026-12-02 (user):** keyring primary, per-connection entries, zero prompts; opt-in save at connect, declined = loose (memory-only, no auto-resume); fallback = single master passphrase encrypted file (argon2 + chacha20poly1305 or `age`) with loud degraded event; per-connection passphrases rejected; Android = Keystore-backed with biometric/device-credential gating, decided at T022.
4. **Thumbnail strategy** (ranged fetch vs full download vs cache keyed by file ID + ETag) — decided in T021.
5. **Crate extraction** is trigger-based (D1), not a task: fires when the client API is stable across a milestone or T027 (second consumer) starts.

## Assumptions

- A free-tier B2 account + test bucket is available for T004; aws-cli/rclone via an S3 key serve as the external oracle.
- Tests are captured fixtures locked per D1; no early CI productization (run locally; add CI when a consumer exists).
- Capabilities plumbing (`AppCapabilities`) exists from T001 so T025 is a config flip, per D6.
