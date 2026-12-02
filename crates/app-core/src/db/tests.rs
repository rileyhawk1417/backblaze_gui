//! DB-level tests for the `db` module (T006 done-conditions):
//!
//! 1. `no_connection_row_persists_a_maybe_secret` — the T009 vault boundary
//!    proven at the storage layer: `connections` stays metadata-only and no
//!    column anywhere looks credential-shaped.
//! 2. Up-migration builds the minimal schema (7 tables, current version).
//! 3. Down-migration to zero leaves zero application tables.
//! 4. Partial down-migration removes exactly its own migration batch.
//!
//! Name-helper tests live inline in [`super::names`] — this module is only
//! for storage-level behaviour.

use crate::db::schema::{self, DOWN_MIGRATIONS, MIGRATION_VERSION, MIGRATIONS, user_version_of};
use crate::db::{ConnectionRow, Database};
use rusqlite::Connection;

/// All application tables (everything not SQLite-internal), sorted.
fn app_table_names(conn: &Connection) -> Vec<String> {
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .expect("table listing prepares");
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .expect("table listing maps");
    rows.map(Result::unwrap).collect()
}

/// Column names of `table`, in declaration order (`PRAGMA table_info`).
fn column_names(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .expect("table_info prepares");
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .expect("table_info maps");
    rows.map(Result::unwrap).collect()
}

/// T009 boundary law, proven at the storage layer: the `connections` table
/// carries connection **metadata only** — no credential column exists and the
/// write surface accepts no secret argument. Secrets live in the vault (T009)
/// keyed by connection id; the worst the DB can leak is an identifier.
#[test]
fn no_connection_row_persists_a_maybe_secret() {
    let db = Database::open_in_memory().unwrap();
    let row = ConnectionRow {
        id: "conn-1".to_owned(),
        display_name: "work laptop".to_owned(),
        // `key_id` is the b2 application-key *identifier* — public metadata
        // an authorized session echoes back on every call — never the key.
        key_id: "key-id-metadata-only".to_owned(),
        api_url: "https://api.example.test".to_owned(),
        download_url: "https://dl.example.test".to_owned(),
        bucket_id: "bucket-id-1".to_owned(),
        bucket_name: "probe-bucket".to_owned(),
        last_authorized: String::new(),
    };
    db.upsert_connection(&row).unwrap();
    db.mark_authorized("conn-1", "2026-12-02T10:00:00.000Z")
        .unwrap();

    // Exact column set, in order — any new column touching this row has to
    // re-litigate the no-secret law here. The guard is scoped to this block:
    // `std::sync::Mutex` is not re-entrant, so holding it across any later
    // `db.` method call would make this thread lock against itself.
    {
        let conn = db.conn_ref();
        assert_eq!(
            column_names(&conn, "connections"),
            vec![
                "id".to_owned(),
                "display_name".to_owned(),
                "key_id".to_owned(),
                "api_url".to_owned(),
                "download_url".to_owned(),
                "bucket_id".to_owned(),
                "bucket_name".to_owned(),
                "last_authorized".to_owned(),
            ],
            "connections must stay metadata-only: no column may carry secret material",
        );

        // And no column *anywhere* in the schema is credential-shaped.
        for table in app_table_names(&conn) {
            for name in column_names(&conn, &table) {
                for marker in [
                    "secret",
                    "password",
                    "app_key",
                    "appkey",
                    "token",
                    "credential",
                    "passphrase",
                ] {
                    assert!(
                        !name.contains(marker),
                        "column {table}.{name} looks credential-shaped; \
                         secrets belong to the vault (T009), never the DB"
                    );
                }
            }
        }
    }

    // Round-trip: exactly the metadata passed in persists — with
    // `mark_authorized`'s server-side stamp applied on top (the local `row`
    // literal predates the stamp, so the expectation is built from it).
    let stored = db.list_connections().unwrap();
    assert_eq!(stored.len(), 1);
    let mut expected = row.clone();
    expected.last_authorized = "2026-12-02T10:00:00.000Z".to_owned();
    assert_eq!(stored[0], expected);
}

/// Up-migrations: a fresh database walks to [`MIGRATION_VERSION`] and exposes
/// exactly the minimal schema — the seven tables, no more, no less.
#[test]
fn up_migration_builds_the_minimal_schema() {
    let conn = Connection::open_in_memory().unwrap();
    assert_eq!(user_version_of(&conn).unwrap(), 0);

    schema::migrate(&conn, MIGRATIONS, DOWN_MIGRATIONS, MIGRATION_VERSION).unwrap();
    assert_eq!(user_version_of(&conn).unwrap(), MIGRATION_VERSION);

    assert_eq!(
        app_table_names(&conn),
        vec![
            "bucket_cache".to_owned(),
            "connections".to_owned(),
            "object_cache".to_owned(),
            "preferences".to_owned(),
            "transfer_checkpoints".to_owned(),
            "transfer_history".to_owned(),
            "transfer_jobs".to_owned(),
        ],
        "minimal schema = exactly these 7 tables",
    );
}

/// Down-migrations to zero: the tables live first (so the drops are exercised
/// on real content), then walking back leaves `user_version = 0` and zero
/// application tables — the recorded down-to-0 contract.
#[test]
fn down_migration_to_zero_leaves_no_application_tables() {
    let conn = Connection::open_in_memory().unwrap();
    schema::migrate(&conn, MIGRATIONS, DOWN_MIGRATIONS, MIGRATION_VERSION).unwrap();

    // Seed each tier so every DROP below runs against real rows.
    conn.execute_batch(
        "INSERT INTO preferences (key, value) VALUES ('probe', 'v');
         INSERT INTO transfer_checkpoints (job_id, payload_json) VALUES (1, '{}');
         INSERT INTO transfer_history (job_id, kind, bucket_id, remote_key,
             local_path, total_bytes, outcome)
             VALUES (1, 'upload', 'b', 'k', '/p', 10, 'Succeeded');
         INSERT INTO transfer_jobs (job_id, kind, bucket_id, remote_key,
             local_path, expected_sha1, parts_sent, parts_total, total_bytes)
             VALUES (1, 'upload', 'b', 'k', '/p', 'deadbeef', 0, 1, 10);
         INSERT INTO bucket_cache (bucket_id, bucket_name, bucket_type, revision)
             VALUES ('b', 'n', 'allPrivate', 1);
         INSERT INTO object_cache (bucket_id, original_key, file_id,
             content_length, content_sha1, content_type, upload_timestamp)
             VALUES ('b', 'k', '4_zf', 10, 'deadbeef', 'text/plain', 1700000000000);
         INSERT INTO connections (id, display_name, key_id, api_url,
             download_url, bucket_id, bucket_name)
             VALUES ('c', 'd', 'k', 'a', 'd', 'b', 'n');",
    )
    .unwrap();
    assert_eq!(app_table_names(&conn).len(), 7);

    schema::migrate(&conn, MIGRATIONS, DOWN_MIGRATIONS, 0).unwrap();
    assert_eq!(user_version_of(&conn).unwrap(), 0);
    assert!(
        app_table_names(&conn).is_empty(),
        "down-to-0 must leave zero application tables (proves the IF EXISTS drops)",
    );
}

/// Partial down-migration: stepping back to version 2 keeps the caches and
/// `connections` but drops every step-3 table — each down step removes
/// exactly its own batch, never a neighbour's.
#[test]
fn partial_down_to_two_keeps_the_first_two_batches() {
    let conn = Connection::open_in_memory().unwrap();
    schema::migrate(&conn, MIGRATIONS, DOWN_MIGRATIONS, 3).unwrap();
    schema::migrate(&conn, MIGRATIONS, DOWN_MIGRATIONS, 2).unwrap();
    assert_eq!(user_version_of(&conn).unwrap(), 2);

    assert_eq!(
        app_table_names(&conn),
        vec![
            "bucket_cache".to_owned(),
            "connections".to_owned(),
            "object_cache".to_owned(),
        ],
        "step-3 batch is gone; steps 1-2 remain",
    );
}
