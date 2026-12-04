# T011 — Durable checkpoints + resume across process death

- **Status:** `in-progress` — **slice 2 landed 2026-12-04**: bucket reconciliation + attach-time orphan sweep (per-bucket lazy-attach law, below). Slice 1 landed 2026-12-03 (`5f12636`). Slice 3 (kill-test harness + live proof) next.
- **Slice-1 laws (as landed):**
  - **Sink seam** mirrors history: `CheckpointSink` (save/clear/load_all) with `NoopCheckpoints` (hostless default), `MemoryCheckpoints` (test disk), `DbCheckpoints` (one `shared_db()` tx via `record_job_with_checkpoint`; `load_unfinished_jobs` LEFT JOINs the shell, `None` = corrupt → interrupt).
  - **Shell content:** serde `CheckpointPayload` (`payload_version` 1 + `PersistedSpec` — sources/destinations as PATHS — + `PersistedLarge`: file_id, completed `(part_number, sha1)` receipts, finished). Memory-source uploads carry their Memory marker and are STRUCTURALLY unresumable (settle failed loud with "in-memory payload" reason + rows cleared). Destination-less downloads ARE resumable re-runs (bytes live on B2). `bytes_done` is NOT persisted.
  - **Write discipline:** initial persist (ledger + shell) lands in `run_job` BEFORE budget acquire — a kill while parked still resumes; initial-write failure settles the job failed pre-op (nothing mutated wire-side). For multipart, the absorb persists synchronously (no await between absorb and persist — the process cannot die between them); incremental failures LOG and are overwritten at the next part boundary.
  - **Settle-clear:** `settle_completed` / `finish_cancelled` / `finish_failed` (+ queued-cancel) clear BOTH rows through the sink after the history write, and db `record_history` deletes ledger+shell in one tx — a settled job leaves no resume state (a failed multipart's progress is forgotten; its cleanup already cancelled the wire file — requeue then starts fresh, or fails loud on a dead file_id until slice 2's reconcile).
  - **Recovery (sync scan, zero in-memory assumption):** `recover_durable` boots a fresh engine then rebuilds — resumable specs land Paused (Queued→Paused leg published; `bytes_done` = completed parts' plan bytes; ledger rows stay); anything non-resumable (no shell, unparseable, version ≠ 1, ledger-kind mismatch, memory payload) INTERRUPTS: failed history row, both rows cleared, best-effort `CancelUpload` spawn when a half-built wire file id was on record. Enqueue ids mint above the recovery ceiling (ids never reused). Recovered jobs resume explicitly (existing `resume_job` FFI — no new surface).
  - **Boot law:** the app singleton (`engine()`) boots `spawn_with_sinks(..., recover: true)`; fresh boots never scan (queued-unclaimed work was never durable).
- **Slice-2 laws (as landed):**
  - **Reconcile is per-bucket, lazy-attach:** the recovery scan never lists (it boots before any session exists — stale persisted connection ids would not resolve at boot); unfinished targets park in `RecoveryReconcile` (locked `PendingReconcile { bucket_id, checks }` on `EngineInner`), and `attach_session` is the sweep trigger (`EngineHandle::recovery_reconcile(connection_id)` async, spawned by `attach_session`). Raced attaches pop distinct targets; an empty pending set returns immediately.
  - **The wire list happens through the sweep, not the scan:** `TransferOp::ListUnfinishedFiles { connection_id, bucket_id }` → `OpReceipt::UnfinishedListed` — reconcile-only receipt; `absorb_receipt` rejects it loud ("UnfinishedListed receipt cannot be absorbed…"). The fresh session id (not the stale persisted one) addresses every reconcile op.
  - **Dead-claim fails loud:** a Paused shell's `file_id` absent from the listing → `core::finish_paused_reconcile` flips Paused→Failed (new legal transition) with reason "server state gone: the bucket no longer lists unfinished file {file_id} (recovery scan claimed it)", history row + both durable rows cleared + events; NO cancel rides for the dead id (nothing exists server-side to cancel). The flip asserts the job is STILL Paused — no-op if the user resumed/reaped between scan and sweep (the job's own wire ops own failures).
  - **Orphans cancel best-effort:** listed file ids NOT owned by any live job's `large.file_id` (all ledger shells recovered as resumable/interrupted + live map records count as owned) get `b2_cancel_large_file` through the fresh session; individual cancel failures are logged (`eprintln!`), never fatal — the target is consumed once it LISTS.
  - **Listing failure stays pending:** a failed `ListUnfinishedFiles` puts the target back in the pending set — the next attach retries; nothing is dropped or flipped on a wire hiccup.
  - **Interrupted rows seed the sweep too:** the slice-1 interrupt path no longer spawns stale-id cancels (a half-built wire file id from a dead process cannot be addressed by the scan — it waits for the attach-time sweep) — memory-payload interruptions leave their wire state to the orphan sweep; their loud failed history row predates it.
  - **Resumable shells stay Pending-untouched:** listed ids owned by Paused shells keep rows + state (sweep never touches owned progress); orphan-cancel failures can leave wire cruft — acceptable (best-effort law), surfaced in the log only.
  - **b2-client walk law → contract doc:** `B2Session::list_unfinished_files_all` walks BOTH continuation keys (`nextFileId` OR `nextFileName` — whichever arrives), stops only when both are null, caps at 100 pages (10,000-file bucket cap).
- **Milestone:** M2 ([index.md](../index.md))
- **Depends on:** [T010](T010-transfer-engine-core.md), [T006](T006-local-db-foundation.md) — checkpoint tables + engine state to persist
- **Design decisions (2026-12-03):**
  - **Persistence is a sync sink seam**, same shape as the T010 slice-4 `TransferHistory` law: engine knows only [`CheckpointSink`] (save/clear/load_all); production sink uses `shared_db()` (engine stays DB-agnostic; `with_sql` keeps bridge from naming rusqlite).
  - **The durable shell** (`transfer_checkpoints.payload_json`) carries a serde `CheckpointPayload`: payload version + a `PersistedSpec` mirror of `JobSpec` (source/destination as PATHS — memory payloads are intentionally NOT resumable) + the multipart progress (file_id, completed part receipts, finished). The `transfer_jobs` row is the ledger the recovery scan reads.
  - **Write discipline (D2.a.3):** the ledger row + initial checkpoint land BEFORE budget acquire (before any op can mutate remote or local state), and each absorb re-writes the checkpoint immediately — a part receipt exists on B2 ⇒ it exists in the DB first. Initial-write failure fails the job loud (no wire mutation happened yet — clean); a failed INCREMENTAL absorb-persist logs and continues (the next part boundary retries the write; failing mid-multipart on a checkpoint hiccup would be worse than continuing).
  - **Recovery lands PAUSED, not auto-running:** the scan rehydrates unfinished ledger rows into the engine as Paused jobs with a progress snapshot; explicit resume finishes them (the kill-test drives `resume`). Memory-payload specs (tests/dev only — the app enqueues from disk) are not resumable and settle Failed with a loud reason, cleaning their ledger rows.
  - **Settle clears the shell:** `record_history` now also deletes the `transfer_checkpoints` row (T006 left the lifecycle to T011 — decided: settled jobs leave no resume data).
  - **Orphan law (slice 2):** recovery reconciles against the bucket via a new `ListUnfinishedFiles` executor op; server-side unfinished files with no matching ledger row are best-effort cancelled; a ledger `file_id` the bucket no longer knows fails loud ("server state gone"). (Refined 2026-12-04, slice 2 as landed: per-bucket **lazy-attach** — the scan parks targets, the sweep runs on first live session.)
- **Slices:**
  - **Slice 1 — persistence + in-process restart:** payload serde model, `CheckpointSink` (no-op/memory/db), ledger+persist hooks owned by the run loop, settle-clear law, recovery scan → Paused-with-snapshot, tests that simulate process death by dropping the engine and rebuilding purely from the sink (zero in-memory assumption, DB-side).
  - **Slice 2 — bucket reconciliation + orphan sweep:** `ListUnfinishedFiles` op (b2-client + real transport arm), reconcile step on recovery, orphan cancel + `server state gone` failures, mock coverage.
  - **Slice 3 — kill-test harness + live proof:** the D2 spike (1 GB upload through the REAL transport, engine killed mid-part, restart + resume completes), orphan-sweep live evidence, docs updates.

## Goal

The D2 invariant, desktop-verified: **every transfer resumable after full process death.** Checkpoints persisted *before* operations start and updated incrementally; startup recovery scans and resumes.

## Approach

- Checkpoint content: job spec, remote state (large-file id/parts from T008), local file path + offset, checksum stream state (resumable hashing strategy decided here — hash-from-zero restart vs persisted hash context; document the choice).
- Write discipline: persist **before** mutating remote/local state (the "resume survives the panic" rule from D2.a item 3 — verified here under process kill, and again under panic in T022 on Android).
- Recovery pass in `app-core` startup: find unfinished jobs, reconcile against the bucket (`b2_list_parts`), resume or mark `interrupted` with a UI-visible reason.
- **Kill-test harness (desktop D2 spike criteria):** scripted test that SIGKILLs the engine process mid-1GB-upload, restarts `app-core`, and completes the resume.

## Done-conditions

- [ ] 1 GB upload survives SIGKILL mid-transfer and completes on restart (automated where possible, evidenced where not)
- [ ] Total-process-death path: state recovers purely from DB + bucket reconciliation, zero in-memory assumption
- [ ] No orphaned/incomplete B2 large files leak: cancel/reconcile covers them (or orphan cleanup documented for T022)

