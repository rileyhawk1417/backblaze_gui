# T006 — Local DB foundation (schema, migrations, no-plaintext rule)

- **Status:** `in-progress` — **landed 2026-12-02, all gates green, awaiting gate review.** Full suite: `cargo test -p app-core` → 62 pass (51 prior + 11 db); `cargo test -p b2-client` → 43 lib + 18 integration; clippy 0 warnings; `cargo fmt --check` clean; `cargo build --workspace` OK.
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md) — needs `app-core` crate slot

## Decision note — library pick

- **`rusqlite` 0.37 with `features = ["bundled"]`** over `sqlx`. Reasons: (a) sync API drops straight into the single-process tokio runtime law (engine owns blocking DB calls; no async-pool lifecycle to manage); (b) offline-build preference — rusqlite 0.37/`libsqlite3-sys` 0.35 were already in the local cargo cache, `sqlx` was not; (c) bundled SQLite 3.50.2 removes the system-libsqlite3 build-failure risk on Linux/Windows/Android (one build path everywhere); (d) hand-rolled `PRAGMA user_version` stepping (~60 lines, verified by probe tests) covers the whole migration need — `refinery`/`sqlx-migrate` would drag in runtime machinery for 3 up/3 down steps.

## Goal

SQLite layer in `app-core` with the schemas every later task builds on (plan §12), migrations in place, no plaintext credentials.

## Approach

- Library choice: **`rusqlite 0.37` (`features = ["bundled"]`)** — see the decision note above. Migrations via hand-rolled `PRAGMA user_version` stepping (see `db/schema.rs`).
- Tables (plan §12, minimal set only): `connections`, `bucket_cache`, `object_cache` (**stores the original key verbatim** — the reversible filename↔key mapping anchor), `transfer_jobs`, `transfer_checkpoints`, `transfer_history`, `preferences`.
- **No credentials in the DB ever** — vault (T009) owns secrets; DB stores references only. `connections` carries **no credential column** (key id only — that's the reference the vault keys on).
- Cache rows carry freshness fields (`last_listed`, etag/generation where applicable) — remote state is never permanently authoritative (§12 rule).
- Design for the filename mapping: NFC normalization + Windows-illegal-char sanitization helpers defined here as pure functions with tests (display mapping lands in T014).

## Implementation notes (Laws proven during build)

- **Module layout** (all under `crates/app-core/src/db/`): `mod.rs` (`Database` over `Arc<Mutex<Connection>>` + row structs + statements), `schema.rs` (`MIGRATIONS`/`DOWN_MIGRATIONS`/`migrate`/`apply_step`), `names.rs` (pure display helpers + inline tests), `tests.rs` (DB-level tests).
- **Migration machinery**: `migrate(conn, MIGRATIONS, DOWN_MIGRATIONS, target)` steps up one batch at a time (`up_migrations[current]`, `user_version = current + 1`) or down (`down_migrations[current - 1]`, `user_version = current - 1`), clamped to `[0, MIGRATION_VERSION]`; refuses databases written by a newer build (bump-above-`MIGRATION_VERSION` → `InvalidParameterName`); mirror guard in the open path.
- **Migration atomicity + statement separator**: each step's SQL **and** the `user_version` bump run inside one `unchecked_transaction`; `apply_step` **normalizes the terminator** (trim end; append `;` exactly once) before appending the `PRAGMA` — proven that a newline is *not* a statement separator and a `CREATE TABLE …)` with no trailing `;` swallows a following `PRAGMA` into a syntax error (Python `sqlite3` probe + `execute_batch` source read).
- **Down-migration contract**: `DOWN_MIGRATIONS[k]` undoes `MIGRATIONS[k]` index-for-index (fixed this session — the array was originally authored reverse; reorder keeps the `down_migrations[current - 1]` formula intact); every drop `IF EXISTS`; down-to-0 leaves zero application tables. **The partial-down test is the canary for down ordering** (down-to-0 passes regardless, since all three steps eventually run).
- **Deadlock law**: `Database.conn` is a non-reentrant `std::sync::Mutex` — never hold a `conn()`/`conn_ref()` guard across another `Database` call (self-deadlock; caught live, guarded in tests).
- **SQL verbatim law**: statement SQL in `mod.rs` matches schema columns/order (`ON CONFLICT` targets, `strftime` stamps, upsert keeps `last_listed` on conflict) — pinned by the exact-column-list credential test.
- **No-secret proof** (`db::tests::no_connection_row_persists_a_maybe_secret`): exact column list for `connections` + ordered credential-marker sweep (`secret/password/app_key/appkey/token/credential/passphrase`) across every table — any future column touching the row must re-litigate here.

## Done-conditions

- [x] Migrations run up/down green; schema matches the minimal set above — **evidence**: `db::tests::up_migration_builds_the_minimal_schema`, `down_migration_to_zero_leaves_no_application_tables`, `partial_down_to_two_keeps_the_first_two_batches` (with rows seeded so the DROPs run against real content); full workspace build green. **BUGS FIXED THIS SESSION**: migration-statement separator (`apply_step` terminator normalization), down-array ordering (reorder to aligned, formula unchanged), test-assert staleness (`mark_authorized` stamps server-side → expectation built as a stamped clone), std-sync-Mutex self-deadlock (guard scoping).
- [x] A test proves no connection row ever persists a secret value — **evidence**: `db::tests::no_connection_row_persists_a_maybe_secret` (exact column list + marker sweep; passes in 0.01s).
- [x] Original-key storage + sanitization helpers unit-tested — **evidence**: `ObjectCacheRow.original_key` stored/round-tripped verbatim; `db::names` 7 inline tests (NFC normalize, illegal-char replacement incl. control chars, trailing dot/space trim, reserved-name prefix, empty→"_", unicode preserved); `db::tests` exercises original-key round-trip.

