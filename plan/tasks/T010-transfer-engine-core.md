# T010 — Transfer engine core (jobs, concurrency budgets, events, retry)

- **Status:** `not-started`
- **Milestone:** M2 ([index.md](../index.md))
- **Depends on:** [T007](T007-client-auth-session-core-calls.md), [T008](T008-client-multipart-large-files.md) — engine drives the client; multipart state feeds resume

## Goal

The "critical component" (plan §9): a concurrent transfer engine in `app-core` that runs **without any UI** — core-as-a-service per D2 — exposing job control and a progress/event stream.

## Approach

- Job model: transfer job = file → (multipart: parts / non-multipart: chunks), with per-job state machine (`queued/running/paused/cancelling/done/failed`).
- **Concurrency budgets:** global Tokio semaphore partitioned **per connection** (minor gap: one account can't starve others); configurable, sane defaults.
- Progress: coarse+fine-grained events over an internal broadcast channel (the FFI/Dart stream in T012 subscribes; UI attach/detach must never affect the engine — D2 invariant).
- Pause/cancel: pause via checkpoint hook (T011); cancel honored where technically supported (plan §9 wording — multipart cancel exists; small uploads are best-effort).
- Retry: per-operation exponential backoff **honoring B2 `Retry-After`**; failed ops re-queue; integrity verification on completion (checksum compare, per T004 verdict).
- Transfer history written to the DB (T006 tables).

## Done-conditions

- [ ] Concurrent multi-connection transfer test: two connections, both progress without starving each other
- [ ] Engine runs headless in a plain Rust binary with no Flutter/UI involvement (the D2 property, desktop-proven)
- [ ] Pause/cancel/retry behaviors verified by tests; Retry-After respected (fixture-based)
- [ ] Integrity check fails loudly on a corrupted transfer (forced test)

