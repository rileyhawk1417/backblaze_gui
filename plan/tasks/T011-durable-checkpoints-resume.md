# T011 — Durable checkpoints + resume across process death

- **Status:** `not-started`
- **Milestone:** M2 ([index.md](../index.md))
- **Depends on:** [T010](T010-transfer-engine-core.md), [T006](T006-local-db-foundation.md) — checkpoint tables + engine state to persist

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

