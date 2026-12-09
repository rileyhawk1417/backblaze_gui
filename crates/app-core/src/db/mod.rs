//! T006 — Local SQLite database foundation (schema + migrations + no-plaintext law).
//!
//! Laws this module owns (task T006):
//! - **All SQLite lives in `app-core`.** `b2-client` stays a pure client (D1).
//! - **No credentials in the DB, ever.** The vault (T009) owns secrets and keys
//!   them by connection id; the `connections` table deliberately has no
//!   credential column. `tests::no_connection_row_persists_a_maybe_secret`
//!   proves the row is secret-free at the byte level on a file-backed DB.
//! - **`object_cache.original_key` stores the remote key verbatim.** NFC
//!   normalization + Windows-illegal-char sanitization are display-side
//!   ([`Database::display_name_of`], surfaced by T014); never bake them into
//!   the stored key.
//! - **`transfer_checkpoints.payload_json` is the durable shell** that T011's
//!   resume hook will read/write; nothing in this module interprets it.
//! - Cache rows carry freshness (`last_listed` stamps ride the same
//!   transaction as their object writes) — remote state is never permanently
//!   authoritative (plan §12).
//!
//! Schema lives in [`schema`] as hand-rolled `PRAGMA user_version` stepping
//! (rusqlite 0.37; `refinery`/`sqlx` were not available offline). See the
//! decision note in `plan/tasks/T006-local-db-foundation.md`.

pub mod names;
pub mod schema;
#[cfg(test)]
mod tests;

pub mod shared;
pub use shared::{DbAccessError, SharedDb, shared_db};

use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, params};

use crate::db::schema::{DOWN_MIGRATIONS, MIGRATION_VERSION, MIGRATIONS};

/// One source of truth for the ledger-row upsert — plain `Connection`
/// callers and checkpoint transactions share it (Transaction derefs to
/// `Connection`).
fn upsert_job_row(conn: &rusqlite::Connection, row: &JobRecord) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO transfer_jobs
            (job_id, kind, bucket_id, remote_key, local_path, expected_sha1,
             acked_sha1, parts_sent, parts_total, total_bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(job_id) DO UPDATE SET
            kind = excluded.kind,
            bucket_id = excluded.bucket_id,
            remote_key = excluded.remote_key,
            local_path = excluded.local_path,
            expected_sha1 = excluded.expected_sha1,
            acked_sha1 = excluded.acked_sha1,
            parts_sent = excluded.parts_sent,
            parts_total = excluded.parts_total,
            total_bytes = excluded.total_bytes,
            updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![
            row.job_id,
            row.kind,
            row.bucket_id,
            row.remote_key,
            row.local_path,
            row.expected_sha1,
            row.acked_sha1,
            row.parts_sent,
            row.parts_total,
            row.total_bytes
        ],
    )?;
    Ok(())
}
/// Opaque handle over a single SQLite connection. Cloning shares the same
/// connection; all access is mutex-serialized (the DB layer is deliberately
/// not an async actor — statements are sub-millisecond and callers hold the
/// guard only for the duration of one method call).
#[derive(Clone, Debug)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Open (creating if needed) a database at `path` with migrations applied
    /// to the current [`schema::MIGRATION_VERSION`].
    pub fn open(path: &std::path::Path) -> rusqlite::Result<Database> {
        Self::open_with(path, MIGRATION_VERSION)
    }

    /// Open with an explicit migration target — used by tests to prove
    /// forward migration and to keep the stepping logic honest.
    pub fn open_with(path: &std::path::Path, migrate_to: usize) -> rusqlite::Result<Database> {
        let conn = Connection::open(path)?;
        // WAL: single-writer durability with concurrent readers; survives the
        // app dying mid-write (T011 resume story).
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5_000)?;
        schema::migrate(&conn, MIGRATIONS, DOWN_MIGRATIONS, migrate_to)?;
        Ok(Database {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// In-memory database for tests.
    pub fn open_in_memory() -> rusqlite::Result<Database> {
        Self::open_with(std::path::Path::new(":memory:"), MIGRATION_VERSION)
    }

    /// Escape hatch for callers that need raw SQL we have not wrapped yet.
    /// Poison recovery: a panic mid-statement rolls the statement back (SQLite
    /// transaction state is on the connection, not the guard), so the app can
    /// keep running after a poisoned mutex — poisoning must never take the
    /// whole GUI down.
    pub fn conn(
        &self,
    ) -> Result<MutexGuard<'_, Connection>, PoisonError<MutexGuard<'_, Connection>>> {
        self.conn.lock()
    }

    fn conn_ref(&self) -> MutexGuard<'_, Connection> {
        match self.conn.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        }
    }

    /// The display-safe name for a stored remote key: NFC-normalize, then
    /// sanitize Windows-illegal characters. Pure function over the stored
    /// (verbatim) key — never store this back.
    pub fn display_name_of(original_key: &str) -> String {
        crate::db::display_name_of(original_key)
    }
}

/// Free-standing so callers can use it before any [`Database`] exists.
pub fn display_name_of(original_key: &str) -> String {
    names::sanitize_windows_name(&names::nfc_normalize(original_key))
}

/// Turn a verbatim key prefix into a LIKE pattern with ESCAPE `'\'`:
/// metacharacters in the key (`%`, `_`, `\`) are escaped, then `%` is
/// appended. `"docs/a%b_"` → `"docs/a\%b\_%"` — matches exactly the keys
/// under that prefix, nothing else (readers in `browse`).
pub(crate) fn like_prefix(prefix: &str) -> String {
    let mut out = String::with_capacity(prefix.len() * 2 + 1);
    for c in prefix.chars() {
        if c == '\\' || c == '%' || c == '_' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// A row of the `connections` table. Carries **no secret material** — the
/// vault (T009) keys secrets by `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionRow {
    pub id: String,
    pub display_name: String,
    pub key_id: String,
    pub api_url: String,
    pub download_url: String,
    pub bucket_id: String,
    pub bucket_name: String,
    pub last_authorized: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BucketCacheRow {
    pub bucket_id: String,
    pub bucket_name: String,
    pub bucket_type: String,
    pub revision: i64,
}

/// A row of the `object_cache` table. `original_key` is the remote key
/// **verbatim** (see module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectCacheRow {
    pub original_key: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
}

/// A row of the `transfer_jobs` table — the live-job mirror the engine and
/// T011's resume hook read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobRecord {
    pub job_id: u64,
    pub kind: String,
    pub bucket_id: String,
    pub remote_key: String,
    pub local_path: String,
    pub expected_sha1: String,
    pub acked_sha1: Option<String>,
    pub parts_sent: u64,
    pub parts_total: u64,
    pub total_bytes: u64,
}

/// A row of the `transfer_history` table — the settled outcome record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRecord {
    pub job_id: u64,
    pub kind: String,
    pub bucket_id: String,
    pub remote_key: String,
    pub local_path: String,
    pub total_bytes: u64,
    pub outcome: String,
    pub error: Option<String>,
}

/// One UTC day of the app-counted wire-usage ledger (T030 s1). B2 exposes
/// no usage/caps API for normal accounts — this is what THAT app sent,
/// additive per completed settle. Day keys are SQLite `date('now')` UTC
/// strings (`YYYY-MM-DD`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageDayRecord {
    pub day: String,
    pub upload_bytes: u64,
    pub download_bytes: u64,
    pub copy_bytes: u64,
    pub deleted_objects: u64,
    pub updated_at_utc: String,
}

/// One persisted batch grouping (T015) with each child's originating spec.
/// `children` pairs the child job id with the engine spec serialized as
/// `PersistedSpec` JSON — written by the facade at register time and read
/// back at boot so recovery can re-enqueue children that neither live, nor
/// settled, nor resumed (a killed folder move must resume WHOLE).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchRecord {
    pub batch_id: u64,
    pub kind: String,
    pub name: String,
    pub root: String,
    pub key_prefix: String,
    pub children: Vec<(u64, String)>,
    /// T029 s4 — planned-download children the user skipped, as `(rel_path,
    /// content_length)` pairs. Empty for every other batch kind. Persisted
    /// so the Transfers view survives restart with the same truth.
    pub skipped: Vec<(String, u64)>,
}

impl Database {
    // -----------------------------------------------------------------------
    // connections
    // -----------------------------------------------------------------------

    /// Insert or update a connection's *metadata*. `last_authorized` is left
    /// as-is on conflict (it is stamped separately by [`mark_authorized`]).
    pub fn upsert_connection(&self, row: &ConnectionRow) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        conn.execute(
            "INSERT INTO connections
                (id, display_name, key_id, api_url, download_url, bucket_id, bucket_name)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                display_name = excluded.display_name,
                key_id = excluded.key_id,
                api_url = excluded.api_url,
                download_url = excluded.download_url,
                bucket_id = excluded.bucket_id,
                bucket_name = excluded.bucket_name",
            params![
                row.id,
                row.display_name,
                row.key_id,
                row.api_url,
                row.download_url,
                row.bucket_id,
                row.bucket_name
            ],
        )?;
        Ok(())
    }

    /// Stamp the RFC 3339 moment a connection was last authorized.
    pub fn mark_authorized(&self, connection_id: &str, rfc3339: &str) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        conn.execute(
            "UPDATE connections SET last_authorized = ?2 WHERE id = ?1",
            params![connection_id, rfc3339],
        )?;
        Ok(())
    }

    pub fn list_connections(&self) -> rusqlite::Result<Vec<ConnectionRow>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT id, display_name, key_id, api_url, download_url, bucket_id, bucket_name,
                    last_authorized
             FROM connections ORDER BY id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ConnectionRow {
                    id: r.get(0)?,
                    display_name: r.get(1)?,
                    key_id: r.get(2)?,
                    api_url: r.get(3)?,
                    download_url: r.get(4)?,
                    bucket_id: r.get(5)?,
                    bucket_name: r.get(6)?,
                    last_authorized: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_connection(&self, connection_id: &str) -> rusqlite::Result<usize> {
        let conn = self.conn_ref();
        conn.execute(
            "DELETE FROM connections WHERE id = ?1",
            params![connection_id],
        )
    }

    // -----------------------------------------------------------------------
    // bucket_cache / object_cache
    // -----------------------------------------------------------------------

    pub fn upsert_bucket(&self, row: &BucketCacheRow) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        conn.execute(
            "INSERT INTO bucket_cache (bucket_id, bucket_name, bucket_type, revision)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(bucket_id) DO UPDATE SET
                bucket_name = excluded.bucket_name,
                bucket_type = excluded.bucket_type,
                revision = excluded.revision,
                last_listed = last_listed",
            params![
                row.bucket_id,
                row.bucket_name,
                row.bucket_type,
                row.revision
            ],
        )?;
        Ok(())
    }

    /// Single-row upsert for incremental listing refreshes. Stamps
    /// `bucket_cache.last_listed` in the same transaction as the object write.
    pub fn upsert_object(&self, bucket_id: &str, row: &ObjectCacheRow) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO object_cache
                (bucket_id, original_key, file_id, content_length, content_sha1,
                 content_type, upload_timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(bucket_id, original_key) DO UPDATE SET
                file_id = excluded.file_id,
                content_length = excluded.content_length,
                content_sha1 = excluded.content_sha1,
                content_type = excluded.content_type,
                upload_timestamp = excluded.upload_timestamp",
            params![
                bucket_id,
                row.original_key,
                row.file_id,
                row.content_length,
                row.content_sha1,
                row.content_type,
                row.upload_timestamp
            ],
        )?;
        Self::stamp_last_listed(&tx, bucket_id)?;
        tx.commit()
    }

    /// Replace a bucket's full cached listing (fresh `b2_list_file_names`
    /// page set): delete the bucket's rows, insert the new set, stamp
    /// freshness — all one transaction so readers never see a half-listing.
    pub fn replace_objects(
        &self,
        bucket_id: &str,
        rows: &[ObjectCacheRow],
    ) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM object_cache WHERE bucket_id = ?1",
            params![bucket_id],
        )?;
        for row in rows {
            tx.execute(
                "INSERT INTO object_cache
                    (bucket_id, original_key, file_id, content_length, content_sha1,
                     content_type, upload_timestamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    bucket_id,
                    row.original_key,
                    row.file_id,
                    row.content_length,
                    row.content_sha1,
                    row.content_type,
                    row.upload_timestamp
                ],
            )?;
        }
        Self::stamp_last_listed(&tx, bucket_id)?;
        tx.commit()
    }

    fn stamp_last_listed(conn: &Connection, bucket_id: &str) -> rusqlite::Result<()> {
        conn.execute(
            "UPDATE bucket_cache SET last_listed = strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE bucket_id = ?1",
            params![bucket_id],
        )?;
        Ok(())
    }

    /// Test seam (browse TTL tests): set the bucket's freshness stamp —
    /// UPSERT so a bucket with no cache row yet also gets one (the real
    /// stamp rides object writes, which always have a bucket row).
    #[cfg(test)]
    pub fn backdate_last_listed(&self, bucket_id: &str, stamp: &str) -> rusqlite::Result<()> {
        self.conn_ref().execute(
            "INSERT INTO bucket_cache (bucket_id, bucket_name, bucket_type, revision, last_listed)
             VALUES (?2, '', '', 0, ?1)
             ON CONFLICT(bucket_id) DO UPDATE SET last_listed = excluded.last_listed",
            params![stamp, bucket_id],
        )?;
        Ok(())
    }

    /// Deep-walk commit helper (T018 tier 3): `replace_objects_under_prefix`
    /// stamps with an UPDATE, which no-ops for a bucket that has no cache
    /// row yet (the bucket-list write normally seeds it). A COMPLETE full
    /// walk must move the stamp even when there was nothing to update —
    /// otherwise tier 2 would read a real full walk as "never listed". Only
    /// runs an INSERT when there is no row to update; an existing row is
    /// left exactly as the replace wrote it.
    pub fn stamp_now_if_missing(&self, bucket_id: &str, bucket_name: Option<&str>) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        conn.execute(
            "INSERT INTO bucket_cache (bucket_id, bucket_name, bucket_type, revision, last_listed)
             SELECT ?1, COALESCE(?2, ''), '', 0, strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE NOT EXISTS (SELECT 1 FROM bucket_cache WHERE bucket_id = ?1)",
            params![bucket_id, bucket_name],
        )?;
        Ok(())
    }

    pub fn list_objects(&self, bucket_id: &str) -> rusqlite::Result<Vec<ObjectCacheRow>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT original_key, file_id, content_length, content_sha1, content_type,
                    upload_timestamp
             FROM object_cache WHERE bucket_id = ?1 ORDER BY original_key",
        )?;
        let rows = stmt
            .query_map([bucket_id], |r| {
                Ok(ObjectCacheRow {
                    original_key: r.get(0)?,
                    file_id: r.get(1)?,
                    content_length: r.get(2)?,
                    content_sha1: r.get(3)?,
                    content_type: r.get(4)?,
                    upload_timestamp: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Cached rows under `prefix` (T014 folder views). `prefix` is a remote
    /// key prefix VERBATIM — LIKE metacharacters (`%`, `_`, `\`) are escaped
    /// so a verbatim key never mis-matches. `prefix = ""` selects the whole
    /// bucket.
    pub fn list_objects_under_prefix(
        &self,
        bucket_id: &str,
        prefix: &str,
    ) -> rusqlite::Result<Vec<ObjectCacheRow>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT original_key, file_id, content_length, content_sha1, content_type,
                    upload_timestamp
             FROM object_cache WHERE bucket_id = ?1 AND original_key LIKE ?2
             ESCAPE '\\' ORDER BY original_key",
        )?;
        let rows = stmt
            .query_map(params![bucket_id, like_prefix(prefix)], |r| {
                Ok(ObjectCacheRow {
                    original_key: r.get(0)?,
                    file_id: r.get(1)?,
                    content_length: r.get(2)?,
                    content_sha1: r.get(3)?,
                    content_type: r.get(4)?,
                    upload_timestamp: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Folder-scoped listing refresh (T014): delete rows UNDER `prefix`
    /// (verbatim-escaped), insert the fresh page set, stamp freshness — one
    /// transaction, so readers never see a half-listing. Prefix-scoped so a
    /// "docs/" refresh never touches "other/" rows; wholesale bucket walks
    /// use [`Self::replace_objects`] (prefix "" = same scope).
    pub fn replace_objects_under_prefix(
        &self,
        bucket_id: &str,
        prefix: &str,
        rows: &[ObjectCacheRow],
    ) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM object_cache WHERE bucket_id = ?1 AND original_key LIKE ?2
             ESCAPE '\\'",
            params![bucket_id, like_prefix(prefix)],
        )?;
        for row in rows {
            tx.execute(
                "INSERT INTO object_cache
                    (bucket_id, original_key, file_id, content_length, content_sha1,
                     content_type, upload_timestamp)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(bucket_id, original_key) DO UPDATE SET
                    file_id = excluded.file_id,
                    content_length = excluded.content_length,
                    content_sha1 = excluded.content_sha1,
                    content_type = excluded.content_type,
                    upload_timestamp = excluded.upload_timestamp",
                params![
                    bucket_id,
                    row.original_key,
                    row.file_id,
                    row.content_length,
                    row.content_sha1,
                    row.content_type,
                    row.upload_timestamp
                ],
            )?;
        }
        Self::stamp_last_listed(&tx, bucket_id)?;
        tx.commit()
    }

    /// Tier-2 search (T018): case-insensitive substring match over one
    /// bucket's cached keys. Matching happens in Rust (Unicode casefold on
    /// both sides) — a substring probe cannot use the key index anyway, and
    /// this keeps non-ASCII keys first-class (SQLite `LIKE` folds ASCII
    /// only). Hit markers were never cached (T014 data-layer law), so every
    /// cached row is a live version. Rows arrive key-sorted; the scan stops
    /// after `limit` matches, with the `limit+1`-th match reported as
    /// honest truncation instead of an extra row.
    pub fn search_objects_substring(
        &self,
        bucket_id: &str,
        query: &str,
        limit: u32,
    ) -> rusqlite::Result<(Vec<ObjectCacheRow>, bool)> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT original_key, file_id, content_length, content_sha1, content_type,
                    upload_timestamp
             FROM object_cache WHERE bucket_id = ?1 ORDER BY original_key",
        )?;
        let needle = query.to_lowercase();
        let mut out = Vec::new();
        let mut truncated = false;
        for row in stmt.query_map(params![bucket_id], |r| {
            Ok(ObjectCacheRow {
                original_key: r.get(0)?,
                file_id: r.get(1)?,
                content_length: r.get(2)?,
                content_sha1: r.get(3)?,
                content_type: r.get(4)?,
                upload_timestamp: r.get(5)?,
            })
        })? {
            let row = row?;
            if !row.original_key.to_lowercase().contains(&needle) {
                continue;
            }
            if out.len() >= limit as usize {
                truncated = true;
                break;
            }
            out.push(row);
        }
        Ok((out, truncated))
    }

    pub fn bucket_last_listed(&self, bucket_id: &str) -> rusqlite::Result<Option<String>> {
        let conn = self.conn_ref();
        conn.query_row(
            "SELECT last_listed FROM bucket_cache WHERE bucket_id = ?1",
            [bucket_id],
            |r| r.get(0),
        )
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
    }

    // -----------------------------------------------------------------------
    // transfer_jobs / transfer_history
    // -----------------------------------------------------------------------

    /// Upsert the live-job mirror record.
    pub fn record_transfer_job(&self, row: &JobRecord) -> rusqlite::Result<()> {
        upsert_job_row(self.conn_ref().deref(), row)
    }

    /// Settle a job: append to history and remove the live-job record AND
    /// its durable checkpoint in one transaction (T011 law: settled jobs
    /// leave no resume shell — a ledger row means unfinished work exists).
    pub fn record_history(&self, row: &HistoryRecord) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO transfer_history
                (job_id, kind, bucket_id, remote_key, local_path, total_bytes,
                 outcome, error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(job_id) DO UPDATE SET
                kind = excluded.kind,
                bucket_id = excluded.bucket_id,
                remote_key = excluded.remote_key,
                local_path = excluded.local_path,
                total_bytes = excluded.total_bytes,
                outcome = excluded.outcome,
                error = excluded.error",
            params![
                row.job_id,
                row.kind,
                row.bucket_id,
                row.remote_key,
                row.local_path,
                row.total_bytes,
                row.outcome,
                row.error
            ],
        )?;
        tx.execute(
            "DELETE FROM transfer_jobs WHERE job_id = ?1",
            params![row.job_id],
        )?;
        tx.execute(
            "DELETE FROM transfer_checkpoints WHERE job_id = ?1",
            params![row.job_id],
        )?;
        // T030 s1 — usage ledger rides the same settle transaction. Only a
        // COMPLETED settle counts: failed/cancelled rows carry partial or
        // no bytes, and a retry later counts ONCE by its completing pass.
        // Lane map: upload/upload-large → upload_bytes; download →
        // download_bytes; copy_move/copy_large/trash_delete → copy_bytes
        // (server-side); perm_delete → +1 deleted object (one emptied
        // key). Day key = SQLite's UTC `date('now')`.
        if row.outcome == "completed" {
            let (up, down, copy, del) = match row.kind.as_str() {
                "upload" => (row.total_bytes, 0, 0, 0),
                "download" => (0, row.total_bytes, 0, 0),
                "copy_move" | "copy_large" | "trash_delete" => (0, 0, row.total_bytes, 0),
                "perm_delete" => (0, 0, 0, 1),
                // Unknown kinds count nothing (honest absence beats a guess).
                _ => (0, 0, 0, 0),
            };
            // Zero-delta settles (unknown kind, zero-byte bookkeeping rows)
            // never create a day row — absent day = no wire traffic (card law).
            if up != 0 || down != 0 || copy != 0 || del != 0 {
                tx.execute(
                    "INSERT INTO daily_usage
                    (day, upload_bytes, download_bytes, copy_bytes, deleted_objects,
                     updated_at_utc)
                 VALUES (date('now'), ?1, ?2, ?3, ?4,
                         strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
                 ON CONFLICT(day) DO UPDATE SET
                    upload_bytes    = upload_bytes    + excluded.upload_bytes,
                    download_bytes  = download_bytes  + excluded.download_bytes,
                    copy_bytes      = copy_bytes      + excluded.copy_bytes,
                    deleted_objects = deleted_objects + excluded.deleted_objects,
                    updated_at_utc  = excluded.updated_at_utc",
                    params![up, down, copy, del],
                )?;
            }
        }
        tx.commit()
    }

    /// Usage-ladder read: the most recent `days` LEDGER days, newest first
    /// (T030 s1). Days with zero recorded usage are absent (the card's
    /// "no wire traffic" state), never zero-filled.
    pub fn usage_days(&self, days: u32) -> rusqlite::Result<Vec<UsageDayRecord>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT day, upload_bytes, download_bytes, copy_bytes,
                    deleted_objects, updated_at_utc
             FROM daily_usage
             ORDER BY day DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([days], |r| {
                Ok(UsageDayRecord {
                    day: r.get(0)?,
                    upload_bytes: r.get(1)?,
                    download_bytes: r.get(2)?,
                    copy_bytes: r.get(3)?,
                    deleted_objects: r.get(4)?,
                    updated_at_utc: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Settled rows, newest first, capped by `limit` (T015 completion: the
    /// History view reads this — never the live jobs map).
    pub fn list_history(&self, limit: u32) -> rusqlite::Result<Vec<HistoryRecord>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT job_id, kind, bucket_id, remote_key, local_path,
                    total_bytes, outcome, error
             FROM transfer_history
             ORDER BY job_id DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit], |r| {
                let error: Option<String> = r.get(7)?;
                Ok(HistoryRecord {
                    job_id: r.get(0)?,
                    kind: r.get(1)?,
                    bucket_id: r.get(2)?,
                    remote_key: r.get(3)?,
                    local_path: r.get(4)?,
                    total_bytes: r.get(5)?,
                    outcome: r.get(6)?,
                    error,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // -----------------------------------------------------------------------
    // transfer_checkpoints (T011's durable shell)
    // -----------------------------------------------------------------------

    pub fn write_checkpoint(&self, job_id: u64, payload_json: &str) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        conn.execute(
            "INSERT INTO transfer_checkpoints (job_id, payload_json) VALUES (?1, ?2)
             ON CONFLICT(job_id) DO UPDATE SET payload_json = excluded.payload_json",
            params![job_id, payload_json],
        )?;
        Ok(())
    }

    pub fn read_checkpoint(&self, job_id: u64) -> rusqlite::Result<Option<String>> {
        let conn = self.conn_ref();
        conn.query_row(
            "SELECT payload_json FROM transfer_checkpoints WHERE job_id = ?1",
            [job_id],
            |r| r.get(0),
        )
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
    }

    pub fn delete_checkpoint(&self, job_id: u64) -> rusqlite::Result<usize> {
        let conn = self.conn_ref();
        conn.execute(
            "DELETE FROM transfer_checkpoints WHERE job_id = ?1",
            [job_id],
        )
    }

    /// Upsert the ledger row AND its durable shell in one transaction —
    /// the checkpoint sink's `save` (T011: a part receipt on B2 exists in
    /// the DB before the next op flies).
    pub fn record_job_with_checkpoint(
        &self,
        row: &JobRecord,
        payload_json: &str,
    ) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        upsert_job_row(&tx, row)?;
        tx.execute(
            "INSERT INTO transfer_checkpoints (job_id, payload_json) VALUES (?1, ?2)
             ON CONFLICT(job_id) DO UPDATE SET payload_json = excluded.payload_json",
            params![row.job_id, payload_json],
        )?;
        tx.commit()
    }

    /// Delete every row of the four transfer tables. The T016 registry
    /// repair re-enqueues persisted batch children that never became
    /// durable at every boot, so an engine test that boots over another
    /// test's batch replays it as live jobs (flake 2026-12-09,
    /// `planned_download_all_skipped_enqueues_nothing`). Test seams clear
    /// the tables before booting instead.
    pub fn wipe_transfer_tables(&self) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM transfer_batches", [])?;
        tx.execute("DELETE FROM transfer_history", [])?;
        tx.execute("DELETE FROM transfer_checkpoints", [])?;
        tx.execute("DELETE FROM transfer_jobs", [])?;
        tx.commit()
    }

    /// Remove both the ledger row and the shell (the sink's `clear`; also
    /// the recovery path's interrupted-settle cleanup).
    pub fn delete_job_and_checkpoint(&self, job_id: u64) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        let tx = conn.unchecked_transaction()?;
        tx.execute("DELETE FROM transfer_jobs WHERE job_id = ?1", [job_id])?;
        tx.execute(
            "DELETE FROM transfer_checkpoints WHERE job_id = ?1",
            [job_id],
        )?;
        tx.commit()
    }

    /// Every unfinished ledger row joined with its shell. `payload_json` is
    /// `None` for a ledger row whose shell vanished (recovery interrupts
    /// such jobs loudly rather than guessing).
    pub fn load_unfinished_jobs(
        &self,
    ) -> rusqlite::Result<Vec<(crate::db::JobRecord, Option<String>)>> {
        use crate::db::JobRecord as Row;
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT j.job_id, j.kind, j.bucket_id, j.remote_key, j.local_path,
                    j.expected_sha1, j.acked_sha1, j.parts_sent, j.parts_total,
                    j.total_bytes, c.payload_json
             FROM transfer_jobs j
             LEFT JOIN transfer_checkpoints c ON c.job_id = j.job_id
             ORDER BY j.job_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    Row {
                        job_id: r.get(0)?,
                        kind: r.get(1)?,
                        bucket_id: r.get(2)?,
                        remote_key: r.get(3)?,
                        local_path: r.get(4)?,
                        expected_sha1: r.get(5)?,
                        acked_sha1: r.get(6)?,
                        parts_sent: r.get(7)?,
                        parts_total: r.get(8)?,
                        total_bytes: r.get(9)?,
                    },
                    r.get(10)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // -----------------------------------------------------------------------
    // batches (T016 slice 3: the persisted grouping + child specs)
    // -----------------------------------------------------------------------

    /// Insert or replace one batch registry row. `children` rides as a JSON
    /// array of `(job_id, spec_json)` pairs (serde tuples; full-width u64).
    pub fn upsert_transfer_batch(&self, row: &BatchRecord) -> rusqlite::Result<()> {
        let children_json = serde_json::to_string(&row.children)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let skipped_json = serde_json::to_string(&row.skipped)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let conn = self.conn_ref();
        conn.execute(
            "INSERT INTO transfer_batches
                (batch_id, kind, name, root, key_prefix, children, skipped)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(batch_id) DO UPDATE SET
                kind = excluded.kind,
                name = excluded.name,
                root = excluded.root,
                key_prefix = excluded.key_prefix,
                children = excluded.children,
                skipped = excluded.skipped",
            params![
                row.batch_id,
                row.kind,
                row.name,
                row.root,
                row.key_prefix,
                children_json,
                skipped_json
            ],
        )?;
        Ok(())
    }

    /// Every persisted batch, ordered by id. Parse errors fail loud — a
    /// corrupt registry row must never silently shrink a folder move.
    pub fn list_transfer_batches(&self) -> rusqlite::Result<Vec<BatchRecord>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT batch_id, kind, name, root, key_prefix, children, skipped
             FROM transfer_batches ORDER BY batch_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(
                |(batch_id, kind, name, root, key_prefix, children_json, skipped_json)| {
                    let children = serde_json::from_str::<Vec<(u64, String)>>(&children_json)
                        .map_err(|e| {
                            rusqlite::Error::FromSqlConversionFailure(
                                batch_id as usize,
                                rusqlite::types::Type::Text,
                                Box::new(e),
                            )
                        })?;
                    let skipped = serde_json::from_str::<Vec<(String, u64)>>(&skipped_json)
                        .map_err(|e| {
                            rusqlite::Error::FromSqlConversionFailure(
                                batch_id as usize,
                                rusqlite::types::Type::Text,
                                Box::new(e),
                            )
                        })?;
                    Ok(BatchRecord {
                        batch_id,
                        kind,
                        name,
                        root,
                        key_prefix,
                        children,
                        skipped,
                    })
                },
            )
            .collect()
    }

    /// Whether `job_id` settled into history (batch registry repair uses
    /// this to distinguish settled children from never-claimed ones).
    pub fn has_history(&self, job_id: u64) -> rusqlite::Result<bool> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare("SELECT 1 FROM transfer_history WHERE job_id = ?1")?;
        let mut rows = stmt.query([job_id])?;
        Ok(rows.next()?.is_some())
    }

    /// The settled row for `job_id` (Leg W boot repair: the registry's
    /// settled child is adopted as a settled view record built from this
    /// row's outcome — the ledger no longer holds settled jobs).
    pub fn history_record(&self, job_id: u64) -> rusqlite::Result<Option<HistoryRecord>> {
        let conn = self.conn_ref();
        let mut stmt = conn.prepare(
            "SELECT job_id, kind, bucket_id, remote_key, local_path, total_bytes, outcome, error
             FROM transfer_history WHERE job_id = ?1",
        )?;
        stmt.query_row([job_id], |r| {
            Ok(HistoryRecord {
                job_id: r.get(0)?,
                kind: r.get(1)?,
                bucket_id: r.get(2)?,
                remote_key: r.get(3)?,
                local_path: r.get(4)?,
                total_bytes: r.get(5)?,
                outcome: r.get(6)?,
                error: r.get(7)?,
            })
        })
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
    }

    /// Highest settled job id (the recovery id-ceiling lift reads this —
    /// fresh ids must never collide with settled history rows).
    pub fn max_history_job_id(&self) -> rusqlite::Result<Option<u64>> {
        let conn = self.conn_ref();
        conn.query_row("SELECT MAX(job_id) FROM transfer_history", [], |r| {
            r.get::<_, Option<i64>>(0).map(|v| v.map(|v| v as u64))
        })
    }

    // -----------------------------------------------------------------------
    // preferences
    // -----------------------------------------------------------------------

    pub fn get_preference(&self, key: &str) -> rusqlite::Result<Option<String>> {
        let conn = self.conn_ref();
        conn.query_row("SELECT value FROM preferences WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .or_else(|err| match err {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
    }

    /// Set a preference; `None` clears it.
    pub fn set_preference(&self, key: &str, value: Option<&str>) -> rusqlite::Result<()> {
        let conn = self.conn_ref();
        match value {
            Some(v) => {
                conn.execute(
                    "INSERT INTO preferences (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![key, v],
                )?;
            }
            None => {
                conn.execute("DELETE FROM preferences WHERE key = ?1", [key])?;
            }
        }
        Ok(())
    }

    /// Row counts over the seven tables — diagnostics/debug helper.
    pub fn row_counts(&self) -> rusqlite::Result<Vec<(&'static str, i64)>> {
        let conn = self.conn_ref();
        let mut out = Vec::new();
        for table in [
            "connections",
            "bucket_cache",
            "object_cache",
            "transfer_jobs",
            "transfer_checkpoints",
            "transfer_history",
            "preferences",
        ] {
            let n = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            out.push((table, n));
        }
        Ok(out)
    }
}
