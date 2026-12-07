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
/// exactly the minimal schema — the nine tables, no more, no less.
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
            "daily_usage".to_owned(),
            "object_cache".to_owned(),
            "preferences".to_owned(),
            "transfer_batches".to_owned(),
            "transfer_checkpoints".to_owned(),
            "transfer_history".to_owned(),
            "transfer_jobs".to_owned(),
        ],
        "minimal schema = exactly these 9 tables",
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
    assert_eq!(app_table_names(&conn).len(), 9);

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

// ---------------------------------------------------- transfer bookkeeping

fn history_row(job_id: u64, outcome: &str, error: Option<&str>) -> crate::db::HistoryRecord {
    crate::db::HistoryRecord {
        job_id,
        kind: "upload".to_string(),
        bucket_id: "bucket".to_string(),
        remote_key: "hist.bin".to_string(),
        local_path: "/tmp/hist.bin".to_string(),
        total_bytes: 10,
        outcome: outcome.to_string(),
        error: error.map(str::to_string),
    }
}

fn job_row(job_id: u64) -> crate::db::JobRecord {
    crate::db::JobRecord {
        job_id,
        kind: "upload".to_string(),
        bucket_id: "bucket".to_string(),
        remote_key: "hist.bin".to_string(),
        local_path: "/tmp/hist.bin".to_string(),
        expected_sha1: "abc".to_string(),
        acked_sha1: None,
        parts_sent: 1,
        parts_total: 1,
        total_bytes: 10,
    }
}

#[test]
fn history_lists_newest_first_and_honors_limit() {
    let db = Database::open_in_memory().unwrap();
    for id in 1..=5u64 {
        db.record_history(&history_row(id, "completed", None))
            .unwrap();
    }
    let rows = db.list_history(3).unwrap();
    assert_eq!(rows.len(), 3, "limit caps the read");
    assert_eq!(rows[0].job_id, 5, "newest first");
    assert_eq!(rows[2].job_id, 3);

    // Failed rows carry their sentence verbatim; clean rows carry None.
    db.record_history(&history_row(9, "failed", Some("sha1 drift")))
        .unwrap();
    let rows = db.list_history(10).unwrap();
    assert_eq!(rows[0].job_id, 9);
    assert_eq!(rows[0].error.as_deref(), Some("sha1 drift"));
    assert!(rows[1].error.is_none());
}

#[test]
fn history_settles_upsert_last_run_wins_and_clears_the_live_job_row() {
    let db = Database::open_in_memory().unwrap();
    db.record_transfer_job(&job_row(7)).unwrap();
    db.record_history(&history_row(7, "failed", Some("disk hiccup")))
        .unwrap();
    // T011 lives one table below this; the jobs row is the live ledger —
    // settling must clear it so a relaunch sees only settled rows.
    let live: i64 = {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.query_row(
            "SELECT COUNT(*) FROM transfer_jobs WHERE job_id = 7",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(live, 0, "settled job leaves the live table");

    // A requeue + re-settle upserts: one row, last outcome wins, no error.
    db.record_transfer_job(&job_row(7)).unwrap();
    db.record_history(&history_row(7, "completed", None))
        .unwrap();
    let (outcome, error): (String, Option<String>) = {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.query_row(
            "SELECT outcome, error FROM transfer_history WHERE job_id = 7",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(outcome, "completed");
    assert_eq!(
        error, None,
        "the failed run's error does not survive the upsert"
    );
    let count: i64 = {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.query_row("SELECT COUNT(*) FROM transfer_history", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(count, 1, "job_id is the primary key — one row per job");
}

#[test]
fn history_error_column_round_trips_only_for_failed_rows() {
    let db = Database::open_in_memory().unwrap();
    db.record_history(&history_row(1, "cancelled", None))
        .unwrap();
    db.record_history(&history_row(2, "failed", Some("sha1 drift")))
        .unwrap();
    let cancelled_err: Option<String> = {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.query_row(
            "SELECT error FROM transfer_history WHERE job_id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(cancelled_err, None, "clean outcomes carry NULL");
    let failed_err: Option<String> = {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.query_row(
            "SELECT error FROM transfer_history WHERE job_id = 2",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(failed_err.as_deref(), Some("sha1 drift"));
}

// ---------------------------------------------------- T030 usage ledger

fn usage_row(
    mut row: crate::db::HistoryRecord,
    kind: &str,
    bytes: u64,
) -> crate::db::HistoryRecord {
    row.kind = kind.to_string();
    row.total_bytes = bytes;
    row
}

#[test]
fn usage_ledger_counts_completed_settles_by_lane() {
    let db = Database::open_in_memory().unwrap();
    db.record_history(&usage_row(history_row(1, "completed", None), "upload", 10))
        .unwrap();
    db.record_history(&usage_row(history_row(2, "completed", None), "upload", 400))
        .unwrap();
    db.record_history(&usage_row(
        history_row(3, "completed", None),
        "download",
        700,
    ))
    .unwrap();
    db.record_history(&usage_row(
        history_row(4, "completed", None),
        "copy_large",
        50,
    ))
    .unwrap();
    db.record_history(&usage_row(
        history_row(5, "completed", None),
        "trash_delete",
        5,
    ))
    .unwrap();
    db.record_history(&usage_row(
        history_row(6, "completed", None),
        "perm_delete",
        999,
    ))
    .unwrap();
    // Failed/cancelled settles carry partial bytes — they never count.
    db.record_history(&usage_row(
        history_row(7, "failed", Some("x")),
        "download",
        600,
    ))
    .unwrap();
    db.record_history(&usage_row(history_row(8, "cancelled", None), "upload", 3))
        .unwrap();
    // Unknown completed kinds count nothing — and never mint a zero row.
    db.record_history(&usage_row(history_row(9, "completed", None), "mystery", 42))
        .unwrap();

    let days = db.usage_days(7).unwrap();
    assert_eq!(days.len(), 1, "all settles land on one UTC day");
    let d = &days[0];
    assert_eq!(d.upload_bytes, 410, "upload lanes add additively");
    assert_eq!(d.download_bytes, 700, "only completed downloads count");
    assert_eq!(d.copy_bytes, 55, "server-side copy lanes fold together");
    assert_eq!(d.deleted_objects, 1, "one emptied key = one deleted object");
    assert!(d.updated_at_utc.ends_with('Z'));
    assert_eq!(d.day.len(), 10, "day key is a YYYY-MM-DD UTC string");
}

#[test]
fn usage_days_orders_newest_first_and_honors_limit() {
    let db = Database::open_in_memory().unwrap();
    {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.execute(
            "INSERT INTO daily_usage (day, upload_bytes, download_bytes, copy_bytes,
                                      deleted_objects, updated_at_utc)
             VALUES ('2026-12-05', 5, 0, 0, 0, 'z'), ('2026-12-06', 7, 8, 9, 1, 'z'),
                    ('2026-12-07', 1, 1, 1, 0, 'z')",
            [],
        )
        .unwrap();
    }
    let days = db.usage_days(2).unwrap();
    assert_eq!(
        days.iter().map(|d| d.day.as_str()).collect::<Vec<_>>(),
        vec!["2026-12-07", "2026-12-06"],
        "newest day first, limit honored"
    );
    assert_eq!(days[1].download_bytes, 8, "backdated rows read back intact");
}

#[test]
fn jobs_rows_upsert_and_carry_the_ledger_fields() {
    let db = Database::open_in_memory().unwrap();
    db.record_transfer_job(&job_row(5)).unwrap();
    let mut row = job_row(5);
    row.parts_sent = 2;
    row.acked_sha1 = Some("def".to_string());
    row.total_bytes = 200;
    db.record_transfer_job(&row).unwrap();
    let (parts, acked, total, updated): (i64, Option<String>, i64, Option<String>) = {
        let conn = db.conn().expect("unpoisoned in tests");
        conn.query_row(
            "SELECT parts_sent, acked_sha1, total_bytes, updated_at FROM transfer_jobs WHERE job_id = 5",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    };
    assert_eq!(parts, 2, "conflict-update refreshes the ledger");
    assert_eq!(acked.as_deref(), Some("def"));
    assert_eq!(total, 200);
    assert!(
        updated.is_some(),
        "the schema comment promises updated_at on conflict-updates"
    );
}

// -----------------------------------------------------------------------
// T011: durable checkpoint persistence — sink-level laws
// -----------------------------------------------------------------------

#[test]
fn record_job_with_checkpoint_upserts_ledger_and_shell_in_one_tx() {
    let db = Database::open_in_memory().unwrap();

    db.record_job_with_checkpoint(&job_row(3), r#"{"payload_version":1}"#)
        .unwrap();
    assert_eq!(
        db.read_checkpoint(3).unwrap().as_deref(),
        Some(r#"{"payload_version":1}"#),
    );
    let count = db
        .conn()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM transfer_jobs WHERE job_id = 3",
            [],
            |r| r.get::<_, u64>(0),
        )
        .unwrap();
    assert_eq!(count, 1, "ledger row landed alongside the shell");

    // Upsert semantics: a newer run overwrites the shell wholesale.
    db.record_job_with_checkpoint(&job_row(3), r#"{"payload_version":1,"updated":true}"#)
        .unwrap();
    assert_eq!(
        db.read_checkpoint(3).unwrap().as_deref(),
        Some(r#"{"payload_version":1,"updated":true}"#),
        "saved shells overwrite (last durable state wins)"
    );
    let count = db
        .conn()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM transfer_jobs WHERE job_id = 3",
            [],
            |r| r.get::<_, u64>(0),
        )
        .unwrap();
    assert_eq!(count, 1, "the upsert never duplicates the ledger row");
}

#[test]
fn load_unfinished_joins_shells_and_flags_missing_ones() {
    let db = Database::open_in_memory().unwrap();
    // 1: ledger + shell (the normal durable pair).
    db.record_job_with_checkpoint(&job_row(1), r#"{"v":1}"#)
        .unwrap();
    // 2: ledger row with NO shell (corrupt persistence — recovery
    // interrupts loud instead of guessing).
    db.record_transfer_job(&job_row(2)).unwrap();
    // 3: a settled job's rows NEVER survive (record_history clears both).
    db.record_job_with_checkpoint(&job_row(3), r#"{"v":3}"#)
        .unwrap();
    db.record_history(&history_row(3, "completed", None))
        .unwrap();

    let rows = db.load_unfinished_jobs().unwrap();
    let ids: Vec<u64> = rows.iter().map(|(r, _)| r.job_id).collect();
    assert_eq!(ids, vec![1, 2], "sorted; settled jobs excluded");
    assert_eq!(
        rows[0].1.as_deref(),
        Some(r#"{"v":1}"#),
        "the shell rides the joined row"
    );
    assert_eq!(
        rows[1].1, None,
        "a shell-less ledger row is recognizable — recovery's Interrupted case"
    );
}

#[test]
fn delete_job_and_checkpoint_clears_both_rows() {
    let db = Database::open_in_memory().unwrap();
    db.record_job_with_checkpoint(&job_row(9), r#"{"v":9}"#)
        .unwrap();
    db.delete_job_and_checkpoint(9).unwrap();
    assert_eq!(db.read_checkpoint(9).unwrap(), None);
    let count = db
        .conn()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM transfer_jobs WHERE job_id = 9",
            [],
            |r| r.get::<_, u64>(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn history_settle_also_clears_the_checkpoint_shell_t011() {
    let db = Database::open_in_memory().unwrap();
    db.record_job_with_checkpoint(&job_row(7), r#"{"v":7}"#)
        .unwrap();
    db.record_history(&history_row(7, "failed", Some("disk hiccup")))
        .unwrap();
    assert!(
        db.read_checkpoint(7).unwrap().is_none(),
        "T011 settled-clear law: a settled job leaves no resume shell"
    );
    let count = db
        .conn()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM transfer_jobs WHERE job_id = 7",
            [],
            |r| r.get::<_, u64>(0),
        )
        .unwrap();
    assert_eq!(count, 0, "and the ledger row is still cleared with it");
}
