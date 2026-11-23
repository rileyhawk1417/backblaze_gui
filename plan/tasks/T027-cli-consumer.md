# T027 — CLI consumer of the core (future, extraction trigger)

- **Status:** `not-started`
- **Milestone:** M7 — future ([index.md](../index.md))
- **Depends on:** [T010](T010-transfer-engine-core.md), [T025](T025-editions-capabilities-config.md) — needs a stable, UI-independent core API

## Goal

Rust CLI consuming the same core (plan §7/Phase 7) — its existence is the **second-consumer condition of the D1 extraction trigger**: when this starts, the client crate extraction conversation fires.

## Approach

- Scope per plan: connection management, bucket/list, upload/download, rename/move/delete, version inspection, JSON output.
- Reuse `app-core` (engine, vault, DB) unchanged; CLI is a third UI, proving the core-as-a-service property again via plain stdin/stdout.
- Optional at plan level — must not delay graphical delivery (plan Phase 7 wording).

## Done-conditions

- [ ] CLI performs the plan-listed operations through the core, sharing all transfer/resume behavior
- [ ] Start of this task: D1 extraction decision explicitly revisited per trigger (review doc)

