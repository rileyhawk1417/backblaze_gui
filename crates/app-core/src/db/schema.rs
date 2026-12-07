//! Hand-rolled SQLite migrations for the T006 local-DB foundation.
//!
//! Strategy: `PRAGMA user_version` stepping (library pick: `rusqlite` with the
//! `bundled` feature — `sqlx`/`refinery` are not pulled in for this).
//!
//! Laws:
//! - Each migration step is atomic: the step's SQL *and* the `user_version`
//!   bump run inside one transaction, so a failed step leaves the schema and
//!   the version marker untouched together.
//! - [`DOWN_MIGRATIONS`] mirrors [`MIGRATIONS`] index-for-index:
//!   `down_migrations[k]` undoes `MIGRATIONS[k]`. Down-migrating all the way
//!   to `0` must leave zero application tables behind — that contract is
//!   proven by [`crate::db::tests`].
//! - Writing `user_version` above [`MIGRATION_VERSION`] is refused: a database
//!   written by a *newer* app build must never be silently torn down.

use rusqlite::Connection;

/// Forward migrations. Running entry `i` (0-indexed) moves the schema from
/// `user_version` `i` to `i + 1`. Together they build the minimal T006
/// schema: `connections`, `bucket_cache`, `object_cache`, `transfer_jobs`,
/// `transfer_checkpoints`, `transfer_history`, `preferences`.
pub const MIGRATIONS: &[&str] = &[
    // Step 1 — connections. The schema deliberately carries **no credential
    // column**: the vault (T009) keys secrets by connection id, and
    // `crate::db::tests::no_connection_row_persists_a_maybe_secret` guards
    // that boundary. `last_authorized` is stamped separately (omitted by the
    // metadata upsert, so it needs a default).
    "CREATE TABLE connections (
        id              TEXT PRIMARY KEY,
        display_name    TEXT NOT NULL,
        key_id          TEXT NOT NULL,
        api_url         TEXT NOT NULL,
        download_url    TEXT NOT NULL,
        bucket_id       TEXT NOT NULL,
        bucket_name     TEXT NOT NULL DEFAULT '',
        last_authorized TEXT NOT NULL DEFAULT ''
    )",
    // Step 2 — bucket + object caches. `object_cache.original_key` stores the
    // remote key **verbatim** (law: no normalization/sanitization touches
    // storage; display mapping is pure and lives in `names`/T014).
    // `bucket_cache.last_listed` is the freshness stamp written in the same
    // transaction as object upserts.
    "CREATE TABLE bucket_cache (
        bucket_id   TEXT PRIMARY KEY,
        bucket_name TEXT NOT NULL,
        bucket_type TEXT NOT NULL,
        revision    INTEGER NOT NULL DEFAULT 0,
        last_listed TEXT
    );

    CREATE TABLE object_cache (
        bucket_id        TEXT NOT NULL,
        original_key     TEXT NOT NULL,
        file_id          TEXT NOT NULL,
        content_length   INTEGER NOT NULL,
        content_sha1     TEXT NOT NULL,
        content_type     TEXT NOT NULL,
        upload_timestamp INTEGER NOT NULL,
        PRIMARY KEY (bucket_id, original_key)
    )",
    // Step 3 — transfer bookkeeping + preferences. All sizes/timestamps stay
    // full-width INTEGER (u64 in Rust); `transfer_checkpoints.payload_json`
    // is T011's durable resume shell; `transfer_jobs.updated_at` is only
    // written on conflict-updates (so it is nullable).
    "CREATE TABLE transfer_jobs (
        job_id        INTEGER PRIMARY KEY,
        kind          TEXT NOT NULL,
        bucket_id     TEXT NOT NULL,
        remote_key    TEXT NOT NULL,
        local_path    TEXT NOT NULL,
        expected_sha1 TEXT NOT NULL,
        acked_sha1    TEXT,
        parts_sent    INTEGER NOT NULL DEFAULT 0,
        parts_total   INTEGER NOT NULL DEFAULT 0,
        total_bytes   INTEGER NOT NULL,
        updated_at    TEXT
    );

    CREATE TABLE transfer_history (
        job_id      INTEGER PRIMARY KEY,
        kind        TEXT NOT NULL,
        bucket_id   TEXT NOT NULL,
        remote_key  TEXT NOT NULL,
        local_path  TEXT NOT NULL,
        total_bytes INTEGER NOT NULL,
        outcome     TEXT NOT NULL,
        error       TEXT
    );

    CREATE TABLE transfer_checkpoints (
        job_id       INTEGER PRIMARY KEY,
        payload_json TEXT NOT NULL
    );

    CREATE TABLE preferences (
        key   TEXT PRIMARY KEY,
        value TEXT
    )",
    // Step 4 — T016 slice 3: the batch registry. A batch is a GROUPING over
    // normal jobs (T015 law), but the grouping itself is not derivable after
    // a process death: children that were queued-but-unclaimed never became
    // durable (fresh-boot law), and settled children leave only a history
    // row. The registry therefore persists the batch's identity AND each
    // child's originating spec (as `PersistedSpec` JSON, additive-law JSON
    // like the checkpoint shells), so a boot can re-enqueue every child that
    // neither lives, nor settled, nor resumed — an interrupted folder move
    // resumes to a correct end state instead of silently shrinking.
    "CREATE TABLE transfer_batches (
        batch_id   INTEGER PRIMARY KEY,
        kind       TEXT NOT NULL,
        name       TEXT NOT NULL,
        root       TEXT NOT NULL,
        key_prefix TEXT NOT NULL,
        children   TEXT NOT NULL
    )",
    // Step 5 (T029 s4) — batch registry skipped children. A planned
    // directory download's skips are per-child truth (rel path + size) that
    // must survive restart exactly like every other batch fact; empty JSON
    // array for all non-download batches. Column-add keeps the ledger rows
    // (a registry table rebuild would orphan nothing here, but there is no
    // reason to churn the ledger for one column).
    "ALTER TABLE transfer_batches ADD COLUMN skipped TEXT NOT NULL DEFAULT '[]'",
    // Step 6 (T030 s1) — app-counted wire-usage ledger (T030). B2 exposes no
    // usage/caps API for normal accounts, so the app counts what IT sends:
    // additive counters keyed by UTC day, upserted once per job's terminal
    // Completed transition. `copy_bytes` = server-side copies (no download
    // bandwidth, still wire traffic worth showing). deleted_objects counts
    // permanently deleted objects incl. purge/empty-trash lanes.
    "CREATE TABLE daily_usage (
        day             TEXT PRIMARY KEY,
        upload_bytes    INTEGER NOT NULL DEFAULT 0,
        download_bytes  INTEGER NOT NULL DEFAULT 0,
        copy_bytes      INTEGER NOT NULL DEFAULT 0,
        deleted_objects INTEGER NOT NULL DEFAULT 0,
        updated_at_utc  TEXT NOT NULL DEFAULT ''
    )",
];

/// Down migrations: `DOWN_MIGRATIONS[k]` undoes `MIGRATIONS[k]`, aligned with
/// the up migration at the same index — `migrate` picks
/// `down_migrations[version - 1]` when stepping from `version` to
/// `version - 1`. Every drop uses `IF EXISTS` so a partially-applied database
/// can still be walked back to a clean `user_version` of `0`.
pub const DOWN_MIGRATIONS: &[&str] = &[
    // Undoes step 1 (connections).
    "DROP TABLE IF EXISTS connections",
    // Undoes step 2 (bucket + object caches).
    "DROP TABLE IF EXISTS object_cache;
     DROP TABLE IF EXISTS bucket_cache",
    // Undoes step 3 (transfer bookkeeping + preferences).
    "DROP TABLE IF EXISTS preferences;
     DROP TABLE IF EXISTS transfer_checkpoints;
     DROP TABLE IF EXISTS transfer_history;
     DROP TABLE IF EXISTS transfer_jobs",
    // Undoes step 4 (batch registry).
    "DROP TABLE IF EXISTS transfer_batches",
    // Undoes step 5 (skipped-children column).
    "ALTER TABLE transfer_batches DROP COLUMN skipped",
    // Undoes step 6 (usage ledger).
    "DROP TABLE IF EXISTS daily_usage",
];

/// Highest `user_version` this build understands; opening through
/// [`crate::db::Database`] migrates to exactly this number.
pub const MIGRATION_VERSION: usize = MIGRATIONS.len();

/// Current schema version stamped in the database header, or `0` for a fresh
/// (as-yet unmigrated) database.
pub fn user_version_of(conn: &Connection) -> rusqlite::Result<usize> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 0 {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "user_version {version} is negative"
        )));
    }
    Ok(version as usize)
}

/// Migrate the schema on `conn` to `target` steps, up **or** down.
///
/// - Refuses targets beyond [`MIGRATION_VERSION`] and databases stamped with
///   a *newer* `user_version`; down-migration is applied the same atomic way.
/// - Each step (SQL + `user_version` bump) commits atomically; a failed step
///   rolls everything back together, leaving the previous version stamped.
pub fn migrate(
    conn: &Connection,
    up_migrations: &[&str],
    down_migrations: &[&str],
    target: usize,
) -> rusqlite::Result<()> {
    let version_count = up_migrations.len();
    if down_migrations.len() != version_count {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "down migration count {} does not mirror {version_count} up steps",
            down_migrations.len()
        )));
    }
    if target > version_count {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "target migration {target} exceeds the known count {version_count}"
        )));
    }
    let mut current = user_version_of(conn)?;
    if current > version_count {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "database is at user_version {current}, newer than this build knows ({version_count})"
        )));
    }

    // Down-stepping: undo step `current` (1-indexed) with
    // `down_migrations[current - 1]`, landing one version lower each pass.
    while current > target {
        let step = down_migrations.get(current - 1).ok_or_else(|| {
            rusqlite::Error::InvalidParameterName(format!(
                "missing down migration for version {current}"
            ))
        })?;
        apply_step(conn, step, current - 1)?;
        current -= 1;
    }

    // Up-stepping: apply `up_migrations[current]` to climb from `current` to
    // `current + 1`, one atomic step at a time.
    while current < target {
        let next = current + 1;
        let step = up_migrations.get(current).ok_or_else(|| {
            rusqlite::Error::InvalidParameterName(format!(
                "missing up migration for version {next}"
            ))
        })?;
        apply_step(conn, step, next)?;
        current = next;
    }
    Ok(())
}

/// Run one migration step inside a transaction that also stamps the new
/// `user_version`, so schema shape and version marker can never disagree.
///
/// The step SQL and the version bump ride in one `execute_batch` call. SQLite
/// refuses to end a `CREATE TABLE …)` statement when the next token is
/// `PRAGMA` (it parses as one statement → syntax error near `user_version`),
/// so the step is `;`-normalized here regardless of how the step text was
/// authored.
fn apply_step(conn: &Connection, sql: &str, version: usize) -> rusqlite::Result<()> {
    let step = sql.trim_end();
    let step = if step.ends_with(';') {
        step.to_owned()
    } else {
        format!("{step};")
    };
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(&format!("{step}\nPRAGMA user_version = {version};"))?;
    tx.commit()
}
