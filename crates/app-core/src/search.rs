//! T018 slice 1 — tier-2 search: bucket-wide substring match over the LOCAL
//! cache (shell-only data layer; the search UI rides the slice that consumes
//! this).
//!
//! Semantics (the honesty bar, per the T018 task file):
//! - **Tier 2 never lies about scope.** Its answer is "what the cached
//!   listing knows, as of the folder-walk stamp" — instant, cheap, and
//!   always labeled with the cache age. A hit is certain (cached = it was
//!   there when the walk ran); a MISS is not "doesn't exist", it is "never
//!   walked yet or not in the cache" — only tier 3's deep walk may assert
//!   absence.
//! - **Freshness is the stamp, not a guess.** `cache_age_secs` is the age
//!   of `bucket_cache.last_listed` — the same stamp T014's TTL rules run
//!   on. `None` = the bucket has never been walked (tier 2 answers empty
//!   and says so honestly).
//! - **Casefold is honest.** Matching folds both sides via full Unicode
//!   lowercase (SQLite `LIKE` folds ASCII only, and a substring probe
//!   cannot use the key index anyway).
//! - **Truncation is declared.** The result never silently drops hits: the
//!   cap reports `truncated: true` when more cached keys also matched.
//!
//! Tier 1 (filter the open folder client-side) and tier 3 (deep walk with
//! live progress + cancel, engine job) live elsewhere; this module is only
//! the cache query.

use crate::browse::stamp_to_age;
use crate::db::Database;

use std::time::{Duration, SystemTime};

/// Match cap per tier-2 query (the `truncated` guard; the UI pages hits if a
/// real corpus ever needs more, it asks for the next page of a deep search —
/// never for more cache scanning).
pub const SEARCH_RESULT_CAP: u32 = 200;

/// One matched object. Shape mirrors `FileEntry` minus sha1 (search results
/// never digest-match; the key carries the full version context).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub key: String,
    pub display_name: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_type: String,
    pub upload_timestamp: u64,
}

/// One tier-2 answer over one bucket's cache.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedSearch {
    pub bucket_id: String,
    /// The query as normalized by the seam (trimmed, casefolded semantics
    /// remain invisible here — matching is case-insensitive by impl, the
    /// echoed text is the trimmed query).
    pub query: String,
    pub hits: Vec<SearchHit>,
    /// More cached keys matched beyond [`SEARCH_RESULT_CAP`].
    pub truncated: bool,
    /// Age of the bucket's listing stamp. `None` = the bucket has never
    /// been walked — the cache is empty, and empty hits mean nothing.
    pub cache_age_secs: Option<u64>,
}

/// Tier-2 search: instant, cache-only, honestly labeled. Never touches the
/// remote (tier 3's job) — an offline db is the whole dependency surface.
pub fn search_cached(
    db: &Database,
    bucket_id: &str,
    query: &str,
) -> Result<CachedSearch, crate::browse::BrowseError> {
    // The freshness stamp is computed regardless of the query: a results card
    // must show it even when the query is empty (empty hits + a fresh stamp
    // is a truthful answer, not an error).
    let cache_age_secs = db
        .bucket_last_listed(bucket_id)
        .map_err(|e| crate::browse::BrowseError::Db(e.to_string()))?
        .and_then(|stamp| stamp_to_age(&stamp, SystemTime::now()))
        .map(|d| Duration::as_secs(&d));

    // A whitespace-only query answers empty: tier 2 searches by name, it is
    // not "list everything" (browse owns that job, paged, with folders).
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(CachedSearch {
            bucket_id: bucket_id.to_owned(),
            query: query.trim().to_owned(),
            hits: Vec::new(),
            truncated: false,
            cache_age_secs,
        });
    }

    let (rows, truncated) = db
        .search_objects_substring(bucket_id, &needle, SEARCH_RESULT_CAP)
        .map_err(|e| crate::browse::BrowseError::Db(e.to_string()))?;
    let hits = rows
        .into_iter()
        .map(|row| {
            let display_name = crate::db::display_name_of(&row.original_key);
            SearchHit {
                key: row.original_key,
                display_name,
                file_id: row.file_id,
                content_length: row.content_length,
                content_type: row.content_type,
                upload_timestamp: row.upload_timestamp,
            }
        })
        .collect();
    Ok(CachedSearch {
        bucket_id: bucket_id.to_owned(),
        query: needle,
        hits,
        truncated,
        cache_age_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{BucketCacheRow, Database, ObjectCacheRow};

    const BUCKET: &str = "bucket-search";

    fn row(key: &str) -> ObjectCacheRow {
        ObjectCacheRow {
            original_key: key.to_owned(),
            file_id: format!("fid-{key}"),
            content_length: key.len() as u64,
            content_sha1: format!("sha-{key}"),
            content_type: "text/plain".to_owned(),
            upload_timestamp: 1_797_000_000_000,
        }
    }

    fn seeded(db: &Database, keys: &[&str], stamp: Option<&str>) {
        db.upsert_bucket(&BucketCacheRow {
            bucket_id: BUCKET.to_owned(),
            bucket_name: "probe".to_owned(),
            bucket_type: "allPrivate".to_owned(),
            revision: 0,
        })
        .unwrap();
        let rows: Vec<ObjectCacheRow> = keys.iter().map(|k| row(k)).collect();
        db.replace_objects(BUCKET, &rows).unwrap();
        if let Some(stamp) = stamp {
            // A stale (far-past) stamp keeps the stamp-age test honest.
            db.backdate_last_listed(BUCKET, stamp).unwrap();
        }
    }

    #[test]
    fn substring_matches_case_insensitive_and_key_sorted() {
        let db = Database::open_in_memory().unwrap();
        seeded(
            &db,
            &[
                "Docs/ReadMe.TXT",
                "deep/readme.md",
                "unrelated.bin",
                "notes/READMe.md",
            ],
            Some("2020-01-01T00:00:00.000Z"),
        );
        let out = search_cached(&db, BUCKET, "readme").unwrap();
        assert_eq!(
            out.hits.iter().map(|h| h.key.as_str()).collect::<Vec<_>>(),
            ["Docs/ReadMe.TXT", "deep/readme.md", "notes/READMe.md"],
            "key-sorted, case-insensitive, substring"
        );
        assert_eq!(out.query, "readme");
        assert!(!out.truncated);
        // A 2020 stamp against "now" is an old age — present and plainly nonzero.
        let age = out.cache_age_secs.unwrap();
        assert!(age > 1_000_000, "ancient stamp, got {age} s");
    }

    #[test]
    fn cap_reports_truncated_and_stops_scan() {
        let db = Database::open_in_memory().unwrap();
        // One more key than the cap matches; the cap must cut at exactly
        // SEARCH_RESULT_CAP hits and declare truncation.
        let keys: Vec<String> = (0..SEARCH_RESULT_CAP + 7)
            .map(|i| format!("hit-{i:04}.bin"))
            .collect();
        let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        seeded(&db, &key_refs, None);
        let out = search_cached(&db, BUCKET, "hit-").unwrap();
        assert_eq!(out.hits.len() as u32, SEARCH_RESULT_CAP);
        assert!(out.truncated, "more matches exist — say so");
        // First hit is the key-sorted floor; the guard cut the tail.
        assert!(out.hits[0].key.ends_with("bin"));
    }

    #[test]
    fn empty_and_whitespace_queries_answer_empty_without_scan() {
        let db = Database::open_in_memory().unwrap();
        seeded(&db, &["a.bin"], None);
        for q in ["", "   "] {
            let out = search_cached(&db, BUCKET, q).unwrap();
            assert!(out.hits.is_empty());
            assert!(!out.truncated);
            assert_eq!(out.query, "");
        }
    }

    #[test]
    fn never_listed_bucket_answers_empty_with_none_staleness() {
        // No bucket_cache row at all: tier 2 must NOT imply "not found".
        let db = Database::open_in_memory().unwrap();
        db.upsert_bucket(&BucketCacheRow {
            bucket_id: BUCKET.to_owned(),
            bucket_name: "probe".to_owned(),
            bucket_type: "allPrivate".to_owned(),
            revision: 0,
        })
        .unwrap();
        let out = search_cached(&db, BUCKET, "anything").unwrap();
        assert_eq!(out.hits.len(), 0);
        assert!(out.cache_age_secs.is_none(), "never walked — no stamp");
    }

    #[test]
    fn hits_carry_display_name_and_full_row_payload() {
        let db = Database::open_in_memory().unwrap();
        // The mapping law exercises fully: decomposed e + combining acute
        // composes to NFC, a Windows-illegal `?` scrubs, key stays verbatim.
        seeded(&db, &["docs/caf\u{65}\u{301}?.md"], None);
        let out = search_cached(&db, BUCKET, "caf").unwrap();
        assert_eq!(out.hits.len(), 1);
        let hit = &out.hits[0];
        assert_eq!(hit.key, "docs/caf\u{65}\u{301}?.md", "key is verbatim");
        assert_eq!(
            hit.display_name, "docs_caf\u{e9}_.md",
            "the whole key is scrubbed as one Windows name — separators too"
        );
        assert_eq!(hit.file_id, "fid-docs/caf\u{65}\u{301}?.md");
        assert_eq!(hit.content_length, "docs/caf\u{65}\u{301}?.md".len() as u64);
        assert_eq!(hit.upload_timestamp, 1_797_000_000_000);
    }
}
