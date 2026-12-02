# T010 — Transfer engine core (jobs, concurrency budgets, events, retry)

- **Status:** `in-progress` — slice 1 **complete (test suite green, gates green), 2026-12-02**; slice 2 (real transport) next. Slicing below decided at start-up.

## Slices

- **Slice 1 — engine skeleton (client-agnostic):** job model + lifecycle state machine (`queued/running/pausing/paused/cancelling/done/failed`, **6 states per task law + `pausing` for in-flight checkpoint arrivals**; outcomes live on the snapshot, not states), event bus (tokio broadcast + snapshot-on-attach — attach/detach can never affect the engine, D2), budget registry (one global semaphore partitioned per connection — conn-permit then global-permit, documented order), retry policy (Retry-After honored clamped `[1,30]`, exponential otherwise, taxonomy-aware: **transport/5xx/retry-after → retry; 400/401/403/InvalidResponse → fail loud immediately** — the client already handles re-auth/rate-retry internally; engine never double-retries those), `TransferOpExecutor` trait seam with hand-rolled boxed futures (**zero new deps**; the engine NEVER imports b2-client — D1 stays clean), headless `examples/engine_smoke.rs` = the D2 property proof. In-memory payloads (Vec<u8>) for the skeleton.
- **Slice 2 — real transport:** executor impl over `B2Session` (uploads/downloads live-verified), disk payloads, integrity sha1 check live.
- **Slice 3 — multipart flow:** `plan_large_parts` → `upload_part` → `finish` driving + per-part checkpoints (pause/cancel between parts), `cancel_large_file` honored live; resume hooks shaped for T011 (re-acquire law already pinned by T008 tests — engine replays it).
- **Slice 4 — history:** transfer records → T006 DB tables (blocked on T006).

**Completed slice 1 — 2026-12-02:**
- Layout: `crates/app-core/src/engine/{mod,core,job,events,budget,executor,retry,tests}.rs` + `examples/engine_smoke.rs`; `app-core` gained `sync` tokio feature + `sha1`/`hex` (dev-visible deps only in tests/example).
- **33 engine+retry tests green ×8 consecutive runs** (`cargo test -p app-core --lib` → 30 lib tests incl. 15 engine + retry unit tests; plus fixture suites: workspace totals b2-client 43 / harness 18 / bridge 8 all green).
- D2 proof: `cargo run -p app-core --example engine_smoke` — 6 jobs across 3 connections, headless, subscriber-drop safe ("engine stayed live while nobody watched the rest").
- Gates: `cargo clippy -p app-core --all-targets` clean; `cargo fmt --all --check` clean; `cargo build --workspace` green.
- Engine laws settled during testing:
  - **Unclaimed jobs settle inline**: `pause()`/`cancel()` on a `Queued` (not-yet-claimed) job settle it synchronously (`stop_queued_job` — two published transitions so the chain stays legal: `Queued→Pausing→Paused`, `Queued→Cancelling→Done`); the pump never claims `Pausing`, so a task-side settle would never happen. Zero-ops guarantee for cancel-before-start is pinned by test.
  - **`requeue()` must notify the pump** — the first implementation forgot `pump.notify_one()` and re-queued jobs sat forever (found by the requeue test).
  - **Post-Ok gate evaluated ONCE** — the two-checkpoint draft could flip `Pausing→Paused` at the cancel-check, observe `Paused→Quit` at the pause-check, and fall into `settle_completed` on a paused record (panic: `Completed-from-Paused`). Now: single `checkpoint()` — cancel wins over pause; pause discards the receipt (resume re-issues the op per the documented small-upload law); then verify → record → complete.
  - **Permit capacity persists after ops finish** (semaphore add/acquire/drop balance) — resumed ops can complete between polls; engine tests prove progress by started-count (`wait_started`), not exact running snapshots.
  - Test-suite gotcha recorded: `wait_state` is async — every call needs `.await`; a dropped future silently no-ops and the test "passes" only when state settled synchronously.

**Deliberate deferrals:** disk streaming (slice 2), multipart checkpoints (slice 3), DB persistence (slice 4), no auto-requeue of failed JOBS in slice 1 (op-level retry covers the task-law "failed ops re-queue"; job-level requeue lands an explicit API with T011 resume).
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

- [x] Concurrent multi-connection transfer test: two connections, both progress without starving each other — `budget_two_connections_progress_without_starvation`, `per_connection_cap_is_never_exceeded`, `global_cap_is_never_exceeded` (engine/tests.rs) — green ×8
- [x] Engine runs headless in a plain Rust binary with no Flutter/UI involvement (the D2 property, desktop-proven) — `cargo run -p app-core --example engine_smoke` → "OK — 6/6 completed, headless, no UI"
- [x] Pause/cancel/retry behaviors verified by tests; Retry-After respected (fixture-based) — `pause_while_op_running_then_resume_completes`, `cancel_before_start_runs_zero_ops`, `cancel_while_op_running_settles_cancelled_after_checkpoint`, `pause_before_start_never_runs_an_op`, `retry_honors_retry_after_then_succeeds` (429 + Retry-After header), `retry_exhaustion_fails_after_max_attempts`, `fatal_400_fails_loud_after_single_attempt`, `exponential_backoff_is_monotone_then_capped` — green
- [x] Integrity check fails loudly on a corrupted transfer (forced test) — `integrity_mismatch_fails_loud`, `integrity_upload_mismatch_fails_loud` — green. Slice-1 remaining: [T011 resume needs engine hook-ups] + slices 2–4.
- [ ] (slice 2+) Real-transport executor over `B2Session`, disk payloads, live integrity
- [ ] (slice 4) History → T006 DB

