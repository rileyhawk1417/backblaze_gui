# T006 — Local DB foundation (schema, migrations, no-plaintext rule)

- **Status:** `not-started`
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md) — needs `app-core` crate slot

## Goal

SQLite layer in `app-core` with the schemas every later task builds on (plan §12), migrations in place, no plaintext credentials.

## Approach

- Library choice: `rusqlite` vs `sqlx` — pick in-task; migrations via `sqlx`/`refinery`. One decision note recorded.
- Tables (plan §12, minimal set only): `connections`, `bucket_cache`, `object_cache` (**stores the original key verbatim** — the reversible filename↔key mapping anchor), `transfer_jobs`, `transfer_checkpoints`, `transfer_history`, `preferences`.
- **No credentials in the DB ever** — vault (T009) owns secrets; DB stores references only.
- Cache rows carry freshness fields (`last_listed`, etag/generation where applicable) — remote state is never permanently authoritative (§12 rule).
- Design for the filename mapping: NFC normalization + Windows-illegal-char sanitization helpers defined here as pure functions with tests (display mapping lands in T014).

## Done-conditions

- [ ] Migrations run up/down green; schema matches the minimal set above
- [ ] A test proves no connection row ever persists a secret value
- [ ] Original-key storage + sanitization helpers unit-tested

