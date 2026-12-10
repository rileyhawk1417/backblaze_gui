//! T014 slice 1 — the browse **data layer** (shell-only; the UI page waits
//! for the user design pass).
//!
//! What lives here (and nowhere else):
//! - **Folder model.** Folders are key-prefixes (plan §6 truth): a bucket is
//!   one flat key space; a folder view of `prefix` = the cached keys under
//!   that prefix split into child folders (anything with a `/` past the
//!   view's prefix) and leaf files.
//! - **Freshness rules.** The cached listing is the default view while
//!   `bucket_cache.last_listed` is younger than [`LISTING_TTL`]; older than
//!   that (or an explicit refresh) triggers a remote page-walk via
//!   [`b2_list_file_names`], whose results REPLACE the cached rows under the
//!   walked prefix. A stale cache therefore never silently masks deletions:
//!   the moment a view is stale it re-walks, and the walk's delete+insert
//!   drops remote-removed keys.
//! - **Hide-marker law (T004 finding).** `b2_list_file_names` returns one
//!   entry per name; a soft-hidden name comes back with `action: "hide"` —
//!   such entries are filtered OUT of the cache and of every view, here, at
//!   the data layer (never re-derived per UI page).
//! - **Pagination.** The walk pages remote (page size [`PAGE_SIZE`]) up to
//!   [`MAX_WALK_PAGES`]; hitting the guard reports `truncated` honestly
//!   rather than pretending the listing is complete. Serving the cache never
//!   freezes: one indexed SQLite range scan per folder view, however large
//!   the bucket (§16 no-freeze condition's data half).
//!
//! The remote fetch is a seam (`FnMut(Option<String>) -> Result<WalkPage,
//! ..>`) so the whole layer is offline-testable: tests drive synthetic walks
//! against an in-memory [`Database`]. The bridge (slice 2) supplies the real
//! closure over the live connection.

use crate::db::{Database, ObjectCacheRow};
use crate::search::SearchHit;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// Cached listing freshness window. Serves the cache when
/// `now - last_listed < TTL`; otherwise the next folder view re-walks
/// remote. 60 s is the T014 locked default (`vetoable at the design pass` —
/// the value lives here, one constant, so a veto is one-line).
pub const LISTING_TTL: Duration = Duration::from_secs(60);

/// Remote walk page size (`maxFileCount`). 1000 = the b2 recommended upper
/// bound; the walk never asks for more per call.
pub const PAGE_SIZE: u32 = 1000;

/// Hard cap on pages per walk (walks of >50 000 keys stop and say so). The
/// honest-truncation law: an incomplete listing is `truncated = true`, never
/// silently partial.
pub const MAX_WALK_PAGES: u32 = 50;

/// An entry as yielded by the remote fetch seam. `action` mirrors the
/// wire (the hide-marker law needs it); everything else is the cache row's
/// payload in wire order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WalkEntry {
    pub key: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
    pub action: Option<String>,
}

/// One remote page (the seam's return shape — mirror of
/// `b2_list_file_names`' pagination fields).
#[derive(Clone, Debug)]
pub struct WalkPage {
    pub entries: Vec<WalkEntry>,
    pub next_file_name: Option<String>,
}

/// A folder view: the leaf files plus the (path-relative) child folders.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderListing {
    /// The view's prefix, verbatim (`""` = bucket root).
    pub prefix: String,
    /// Child folder names, prefix-relative, trailing `/` kept, sorted.
    pub folders: Vec<String>,
    /// Leaf files under the prefix, key-sorted (cache order, verbatim keys).
    pub files: Vec<FileEntry>,
    /// True when served from the cache without a remote walk (the listing
    /// was fresh per [`LISTING_TTL`] and `force_refresh` was not set).
    pub from_cache: bool,
    /// The walk hit [`MAX_WALK_PAGES`] mid-stream: the view is a prefix of
    /// the real listing (cache + view flagged; never silently partial).
    pub truncated: bool,
    /// Pages the walk consumed (0 when served from cache).
    pub pages_walked: u32,
}

/// A leaf file in a view. `key` is verbatim (remote truth for transfers);
/// `display_name` is the mapped, NFC-normalized, Windows-safe leaf for UI
/// (the names law — mapping is display-side only, never stored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub key: String,
    pub display_name: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
}

#[derive(Debug)]
pub enum BrowseError {
    /// Cache read/write failure (`rusqlite` message verbatim).
    Db(String),
    /// Remote fetch seam failed. Structured so the bridge can rebuild the
    /// T007 taxonomy: `Some(status)` = B2 answered (code/message verbatim);
    /// `None` = transport or wire-contract failure (no b2 body). The seam
    /// owns retry/re-auth — only terminal errors cross here.
    Listing {
        status: Option<u16>,
        code: String,
        message: String,
    },
}

impl std::fmt::Display for BrowseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrowseError::Db(e) => write!(f, "browse cache error: {e}"),
            BrowseError::Listing {
                status,
                code,
                message,
            } => match status {
                Some(status) => write!(f, "listing failed ({status} {code}): {message}"),
                None => write!(f, "listing failed: {message}"),
            },
        }
    }
}

/// The Connection facade is the shell-path fetch; map its taxonomy-shape
/// error into the seam's (app-core-internal — nothing crosses the boundary).
impl From<crate::connection::ConnectionError> for BrowseError {
    fn from(err: crate::connection::ConnectionError) -> Self {
        match err {
            crate::connection::ConnectionError::B2 {
                status,
                code,
                message,
                retry_after: _,
            } => BrowseError::Listing {
                status: Some(status),
                code,
                message,
            },
            crate::connection::ConnectionError::Transport { message } => BrowseError::Listing {
                status: None,
                code: String::new(),
                message,
            },
            crate::connection::ConnectionError::InvalidResponse { what } => BrowseError::Listing {
                status: None,
                code: "invalid_response".to_owned(),
                message: what,
            },
        }
    }
}

/// The per-bucket freshness stamp, as SQLite wrote it
/// (`%Y-%m-%dT%H:%M:%fZ` → e.g. `2026-12-05T03:12:34.567Z`). Always UTC,
/// always has the three-digit fraction.
pub(crate) fn stamp_to_age(stamp: &str, now: SystemTime) -> Option<Duration> {
    const B: &str = "stamp must be `YYYY-MM-DDTHH:MM:SS.sssZ` (SQLite %Y-%m-%dT%H:%M:%fZ)";
    let stamp = stamp.strip_suffix('Z').expect(B);
    let split = |sep: char, idx: usize| -> u32 {
        stamp
            .get(idx..idx + 2)
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| panic!("{B} ({sep})"))
    };
    let year: i64 = stamp.get(0..4)?.parse().ok()?;
    let month = split('m', 5);
    let day = split('d', 8);
    let hour = split('h', 11);
    let minute = split('m', 14);
    let sec = split('s', 17);
    let millis: u32 = stamp
        .get(19..23)? // ".SSS"
        .strip_prefix('.')?
        .parse()
        .ok()?;

    // days_from_civil (Howard Hinnant) — civil date → days since 1970-01-01.
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let mp = (i64::from(month) + 9) % 12; // March = 0 … February = 11
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    let days = era * 146_097 + doe - 719_468;

    let epoch_secs: u64 =
        (days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(sec))
            .try_into()
            .ok()?;
    let stamp_at = SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(epoch_secs))
        .and_then(|t| t.checked_add(Duration::from_millis(u64::from(millis))));

    // Age of the stamp relative to `now`; the future (clock skew) counts as
    // maximally fresh (age 0), never as an error.
    match stamp_at {
        Some(t) => match now.duration_since(t) {
            Ok(age) => Some(age),
            Err(_) => Some(Duration::ZERO),
        },
        None => None,
    }
}

/// The hide-marker law: a `b2_list_file_names` entry whose action is
/// `"hide"` is a soft-hidden name — dropped at the data layer (never cached,
/// never displayed). Everything else (plain uploads, folder-marker rows,
/// unknown future actions) passes.
fn is_hide_hidden(entry: &WalkEntry) -> bool {
    entry.action.as_deref() == Some("hide")
}

/// Cache row list → folder view (the §6 prefix model). Rows must be
/// key-sorted (the cache queries guarantee it).
fn slice_into_view(prefix: &str, rows: Vec<ObjectCacheRow>) -> FolderListing {
    let mut folders = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    for row in rows {
        // The remainder of the key past the view prefix (rows came from an
        // under-prefix query, so the strip always lands).
        let rest = row
            .original_key
            .strip_prefix(prefix)
            .unwrap_or(row.original_key.as_str());
        match rest.find('/') {
            // Child folder: the segment before the first `/`, plus the
            // separator (`docs/readme.md` and `docs/x/y.bin` both yield
            // the folder `docs/`).
            Some(cut) => {
                folders.insert(rest[..cut + 1].to_owned());
            }
            // Leaf file. A key may be a suffix of its own prefix only when
            // the caller asked a prefix that does not sit on a `/` boundary —
            // the UI only builds boundary prefixes (bridge slice 2 law), so
            // this never trims a real key in practice.
            None => files.push(FileEntry {
                display_name: crate::db::display_name_of(rest),
                key: row.original_key,
                file_id: row.file_id,
                content_length: row.content_length,
                content_sha1: row.content_sha1,
                content_type: row.content_type,
                upload_timestamp: row.upload_timestamp,
            }),
        }
    }
    FolderListing {
        prefix: prefix.to_owned(),
        folders: folders.into_iter().collect(),
        files,
        from_cache: true,
        truncated: false,
        pages_walked: 0,
    }
}

/// Rows under `prefix` → cache rows (the write-side mapping, with the
/// hide-marker law applied).
pub(crate) fn rows_under<'a>(entries: impl IntoIterator<Item = &'a WalkEntry>) -> Vec<ObjectCacheRow> {
    entries
        .into_iter()
        .filter(|e| !is_hide_hidden(e))
        .map(|e| ObjectCacheRow {
            original_key: e.key.clone(),
            file_id: e.file_id.clone(),
            content_length: e.content_length,
            content_sha1: e.content_sha1.clone(),
            content_type: e.content_type.clone(),
            upload_timestamp: e.upload_timestamp,
        })
        .collect()
}

/// The folder-view seam: serve the cached listing while fresh, walk remote
/// when stale or forced. One view, one transaction pair — see the module
/// docs for the rules.
///
/// `fetch_page(start)` fetches ONE remote page under `prefix`, in
/// `next_file_name` continuation chain: the walk passes the previous page's
/// `next` back in until it returns `None`. The seam owns networking,
/// retry, and re-auth (this function is offline-friendly by construction).
///
/// The same law serves the T016 enqueue-side freshness gate
/// ([`listing_is_fresh`]): ids handed to copy/move/rename come from the
/// cache the freshness walk currently believes — §12 originals re-listed,
/// not assumed.
pub fn listing_is_fresh(db: &Database, bucket_id: &str, now: SystemTime) -> bool {
    // A Db failure means freshness cannot be PROVEN — refuse (false). The
    // browse view reports Db errors as errors instead; the enqueue side
    // takes the conservative branch because its caller is about to send
    // wire calls shaped by possibly-dead ids.
    db.bucket_last_listed(bucket_id)
        .unwrap_or(None)
        .and_then(|stamp| stamp_to_age(&stamp, now))
        .is_some_and(|age| age < LISTING_TTL)
}

pub fn list_folder<F>(
    db: &Database,
    bucket_id: &str,
    prefix: &str,
    force_refresh: bool,
    mut fetch_page: F,
) -> Result<FolderListing, BrowseError>
where
    F: FnMut(Option<String>) -> Result<WalkPage, BrowseError>,
{
    // ---- decide: serve cache or walk remote -------------------------------
    let fresh = db
        .bucket_last_listed(bucket_id)
        .map_err(|e| BrowseError::Db(e.to_string()))?
        .and_then(|stamp| stamp_to_age(&stamp, SystemTime::now()))
        .is_some_and(|age| age < LISTING_TTL);

    if fresh && !force_refresh {
        let rows = db
            .list_objects_under_prefix(bucket_id, prefix)
            .map_err(|e| BrowseError::Db(e.to_string()))?;
        return Ok(slice_into_view(prefix, rows));
    }

    // ---- walk: page the remote prefix until exhausted (or capped) ---------
    let mut collected: Vec<WalkEntry> = Vec::new();
    let mut next: Option<String> = None;
    let mut pages_walked = 0u32;
    let mut truncated = false;
    loop {
        let page = fetch_page(next.clone())?;
        pages_walked += 1;
        let (entries, page_next) = (page.entries, page.next_file_name);
        collected.extend(entries.into_iter().filter(|e| !is_hide_hidden(e)));
        match page_next {
            Some(n) => {
                next = Some(n);
                if pages_walked == MAX_WALK_PAGES {
                    truncated = true;
                    break;
                }
            }
            None => break,
        }
    }

    // ---- replace the cached rows under the walked prefix, all one tx ------
    db.replace_objects_under_prefix(bucket_id, prefix, &rows_under(&collected))
        .map_err(|e| BrowseError::Db(e.to_string()))?;

    // The view is re-read from the cache after the write: one source of
    // truth (what a sub-view could see is what THIS view shows).
    let rows = db
        .list_objects_under_prefix(bucket_id, prefix)
        .map_err(|e| BrowseError::Db(e.to_string()))?;
    let mut view = slice_into_view(prefix, rows);
    view.from_cache = false;
    view.truncated = truncated;
    view.pages_walked = pages_walked;
    Ok(view)
}

// ---- T018 tier 3: the deep walk -------------------------------------------
//
// The honest-completeness tier. Tier 2 answers only what the cache knows; a
// deep walk pages the WHOLE bucket remote (root prefix), refreshing the
// cache with the ordinary T014 commit — delete + insert + stamp in one
// transaction — whose responsibility sits with the caller (`deep_search`,
// which also owns progress flow and cancellation). Matching runs the SAME
// casefold predicate tier 2 runs (full `to_lowercase` on both sides), so
// the tiers can never disagree about what a query matches.
//
// Cancellation is only ever checked BETWEEN pages (one remote call is the
// smallest natural step) and a cancelled walk commits NOTHING: a partial
// listing must never claim freshness, so the stamp stays untouched.

/// One progress tick per walked page. `page_hits` holds ONLY this page's
/// matches (walk order = key order); consumers accumulate.
#[derive(Clone, Debug, PartialEq)]
pub struct DeepWalkEvent {
    pub pages_walked: u32,
    pub objects_seen: u64,
    pub page_hits: Vec<SearchHit>,
}

/// The walk's end state. The cache commit, the stamp and the cancel flag
/// are all the caller's to honor — `walk_deep` itself never writes.
#[derive(Clone, Debug, PartialEq)]
pub struct DeepWalkReport {
    pub pages_walked: u32,
    pub objects_seen: u64,
    /// The page cap stopped the walk: everything seen is real, but the
    /// bucket has more keys past the last fetched page. Declared, never
    /// silent (tier law).
    pub truncated: bool,
    /// The operator stopped it — report is partial; commit NOTHING.
    pub cancelled: bool,
    /// Every non-hidden entry seen (walk order = key order) — the commit's
    /// input.
    pub collected: Vec<WalkEntry>,
    pub hits: Vec<SearchHit>,
    /// More keys matched than the hit cap holds; declared at the terminal.
    pub hits_truncated: bool,
}

/// Deep-walk limits. The service passes the production constants
/// ([`MAX_DEEP_WALK_PAGES`], [`DEEP_SEARCH_HIT_CAP`]); tests pass small
/// ones so the cap paths stay millisecond-fast.
#[derive(Clone, Copy, Debug)]
pub struct DeepWalkLimits {
    pub max_pages: u32,
    pub hit_cap: u32,
}

/// Production deep-walk page cap: 1000 pages × [`PAGE_SIZE`] = up to one
/// million keys per walk; bigger buckets stop declaring `truncated` rather
/// than walking unbounded.
pub const MAX_DEEP_WALK_PAGES: u32 = 1000;

/// Production hit cap per deep search. Tier 3 is the completeness tier, so
/// the ceiling is generous; crossing it is declared, never silent.
pub const DEEP_SEARCH_HIT_CAP: u32 = 2000;

/// One `SearchHit` from a walked entry — the same shape tier 2 returns for
/// every matched row, so the results view needs no third mapping.
fn search_hit_of(entry: &WalkEntry) -> SearchHit {
    SearchHit {
        key: entry.key.clone(),
        display_name: crate::db::display_name_of(&entry.key),
        file_id: entry.file_id.clone(),
        content_length: entry.content_length,
        content_type: entry.content_type.clone(),
        upload_timestamp: entry.upload_timestamp,
    }
}

/// The tier-3 walk: page the bucket's full key space (root), hiding soft-
/// deleted names, matching the tier-2 casefold predicate, and emitting one
/// [`DeepWalkEvent`] per page. Never touches the cache or the stamp —
/// the caller commits on completion and only on completion.
///
/// A whitespace/empty query is a caller bug the UI cannot produce; walk
/// nothing and answer an empty report (truthful: nothing was searched).
pub fn walk_deep<F, O>(
    query: &str,
    limits: DeepWalkLimits,
    mut fetch_page: F,
    mut on_event: O,
    cancel: &AtomicBool,
) -> Result<DeepWalkReport, BrowseError>
where
    F: FnMut(Option<String>) -> Result<WalkPage, BrowseError>,
    O: FnMut(DeepWalkEvent),
{
    let needle = query.trim().to_lowercase();
    let mut report = DeepWalkReport {
        pages_walked: 0,
        objects_seen: 0,
        truncated: false,
        cancelled: false,
        collected: Vec::new(),
        hits: Vec::new(),
        hits_truncated: false,
    };
    if needle.is_empty() {
        return Ok(report);
    }

    let mut next: Option<String> = None;
    loop {
        // Between pages — the only cancel point. The current page's data
        // still lands (it was already fetched); no further call happens.
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }

        let page = fetch_page(next.clone())?;
        report.pages_walked += 1;
        let (entries, page_next) = (page.entries, page.next_file_name);
        let hits_before = report.hits.len();
        for entry in entries {
            // The hide-marker law: soft-hidden names never count, never
            // match, never commit (same rule the folder walks run).
            if is_hide_hidden(&entry) {
                continue;
            }
            report.objects_seen += 1;
            if entry.key.to_lowercase().contains(&needle) {
                if (report.hits.len() as u32) < limits.hit_cap {
                    report.hits.push(search_hit_of(&entry));
                } else {
                    // Never silent: the terminal reports hits_truncated.
                    report.hits_truncated = true;
                }
            }
            report.collected.push(entry);
        }
        on_event(DeepWalkEvent {
            pages_walked: report.pages_walked,
            objects_seen: report.objects_seen,
            page_hits: report.hits[hits_before..].to_vec(),
        });

        match page_next {
            Some(n) => {
                next = Some(n);
                if report.pages_walked == limits.max_pages {
                    report.truncated = true;
                    break;
                }
            }
            None => break,
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn row(key: &str) -> ObjectCacheRow {
        ObjectCacheRow {
            original_key: key.to_owned(),
            file_id: format!("fid-{key}"),
            content_length: key.len() as u64,
            content_sha1: format!("sha-{key}"),
            content_type: "application/octet-stream".to_owned(),
            upload_timestamp: 1_797_000_000_000,
        }
    }

    fn walk(key: &str, action: Option<&str>) -> WalkEntry {
        WalkEntry {
            key: key.to_owned(),
            file_id: format!("fid-{key}"),
            content_length: key.len() as u64,
            content_sha1: format!("sha-{key}"),
            content_type: "application/octet-stream".to_owned(),
            upload_timestamp: 1_797_000_000_000,
            action: action.map(str::to_owned),
        }
    }

    fn page(keys: &[&str], next: Option<&str>) -> WalkPage {
        WalkPage {
            entries: keys.iter().map(|k| walk(k, None)).collect(),
            next_file_name: next.map(str::to_owned),
        }
    }

    /// Seed a fresh (TTL-valid) cache for `bucket` with `keys`. The bucket
    /// cache row exists first — the freshness stamp's UPDATE needs it.
    fn seeded_fresh(db: &Database, bucket: &str, keys: &[&str]) {
        db.upsert_bucket(&crate::db::BucketCacheRow {
            bucket_id: bucket.to_owned(),
            bucket_name: "probe".to_owned(),
            bucket_type: "allPrivate".to_owned(),
            revision: 0,
        })
        .unwrap();
        let rows: Vec<ObjectCacheRow> = keys.iter().map(|k| row(k)).collect();
        db.replace_objects(bucket, &rows).unwrap();
    }

    /// Make the bucket's listing stamp older than the TTL.
    fn age_past_ttl(db: &Database, bucket: &str) {
        db.backdate_last_listed(bucket, "2020-01-01T00:00:00.000Z")
            .unwrap();
    }

    const BUCKET: &str = "bucket-1";

    #[test]
    fn ttl_fresh_serves_cache_without_walk() {
        let db = Database::open_in_memory().unwrap();
        seeded_fresh(&db, BUCKET, &["a.txt", "b/c.txt"]);
        let calls = AtomicUsize::new(0);
        let view = list_folder(&db, BUCKET, "", false, |_start| {
            calls.fetch_add(1, Ordering::SeqCst);
            unreachable!("fresh cache must not trigger a walk");
        })
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(view.from_cache);
        assert!(!view.truncated);
        assert_eq!(view.pages_walked, 0);
        let leaf_keys: Vec<&str> = view.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(leaf_keys, ["a.txt"]);
        assert_eq!(view.folders, ["b/"]);
    }

    #[test]
    fn ttl_stale_walks_and_replaces_dropping_remote_deletions() {
        let db = Database::open_in_memory().unwrap();
        seeded_fresh(&db, BUCKET, &["a.txt", "deleted-on-remote.txt", "b/c.txt"]);
        age_past_ttl(&db, BUCKET);
        // The walk sees only `a.txt` — `deleted-on-remote.txt` is gone up
        // there; the replace must drop it from the cache too.
        let mut seen_starts: Vec<Option<String>> = Vec::new();
        let view = list_folder(&db, BUCKET, "", false, |start| {
            seen_starts.push(start);
            Ok(page(&["a.txt"], None))
        })
        .unwrap();
        assert_eq!(seen_starts, [None]);
        assert!(!view.from_cache);
        assert_eq!(view.pages_walked, 1);
        let keys: Vec<&str> = view.files.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, ["a.txt"]);
        assert_eq!(db.list_objects(BUCKET).unwrap().len(), 1);
        // Freshness re-stamped by the walk: the NEXT view serves cache.
        assert!(
            db.bucket_last_listed(BUCKET)
                .unwrap()
                .unwrap()
                .starts_with("2")
        );
    }

    #[test]
    fn forced_refresh_walks_even_when_fresh() {
        let db = Database::open_in_memory().unwrap();
        seeded_fresh(&db, BUCKET, &["a.txt"]);
        let view = list_folder(&db, BUCKET, "", true, |_start| Ok(page(&["f.txt"], None))).unwrap();
        assert!(!view.from_cache);
        assert_eq!(view.files[0].key, "f.txt");
    }

    #[test]
    fn walk_pages_until_exhaustion_passing_next_back() {
        let db = Database::open_in_memory().unwrap();
        age_past_ttl(&db, BUCKET);
        let mut seen_starts: Vec<Option<String>> = Vec::new();
        let view = list_folder(&db, BUCKET, "", false, |start| {
            seen_starts.push(start);
            match seen_starts.len() {
                1 => Ok(page(&["k001"], Some("k002"))),
                2 => Ok(page(&["k002"], Some("k003"))),
                _ => Ok(page(&["k003"], None)),
            }
        })
        .unwrap();
        assert_eq!(seen_starts[1].as_deref(), Some("k002"));
        assert_eq!(seen_starts[2].as_deref(), Some("k003"));
        assert_eq!(view.pages_walked, 3);
        assert_eq!(db.list_objects(BUCKET).unwrap().len(), 3);
    }

    #[test]
    fn walk_cap_reports_truncation_honestly() {
        let db = Database::open_in_memory().unwrap();
        age_past_ttl(&db, BUCKET);
        let seq = AtomicUsize::new(0);
        let view = list_folder(&db, BUCKET, "", false, |start| {
            let key = match &start {
                Some(k) => k.clone(),
                None => "k000".to_owned(),
            };
            seq.fetch_add(1, Ordering::SeqCst);
            Ok(WalkPage {
                entries: vec![walk(&key, None)],
                next_file_name: Some(format!("k{:03}", seq.load(Ordering::SeqCst))),
            })
        })
        .unwrap();
        assert!(view.truncated);
        assert_eq!(view.pages_walked, MAX_WALK_PAGES);
        // Cached anyway (the visible prefix of the listing IS the truth we
        // saw), from_cache=false on this fresh walk.
        assert!(!view.from_cache);
        assert_eq!(
            db.list_objects(BUCKET).unwrap().len(),
            MAX_WALK_PAGES as usize
        );
    }

    #[test]
    fn hide_markers_filtered_out_of_cache_and_view() {
        let db = Database::open_in_memory().unwrap();
        age_past_ttl(&db, BUCKET);
        let page = WalkPage {
            entries: vec![
                walk("keep.txt", None),
                walk("soft-deleted.txt", Some("hide")),
            ],
            next_file_name: None,
        };
        list_folder(&db, BUCKET, "", false, |_| Ok(page.clone())).unwrap();
        let keys: Vec<String> = db
            .list_objects(BUCKET)
            .unwrap()
            .into_iter()
            .map(|r| r.original_key)
            .collect();
        assert_eq!(keys, ["keep.txt"]);
    }

    #[test]
    fn folder_view_slices_prefix_space_into_folders_and_leaves() {
        let db = Database::open_in_memory().unwrap();
        seeded_fresh(
            &db,
            BUCKET,
            &[
                "a.txt",
                "docs/readme.md",
                "docs/x/y.bin",
                "notes/",
                "zé/é.txt", // NFC composed é — display mapping is NFC-side
            ],
        );
        let view = list_folder(&db, BUCKET, "", false, |_| {
            unreachable!("fresh");
        })
        .unwrap();
        assert_eq!(view.folders, ["docs/", "notes/", "zé/"]);
        assert_eq!(view.files.len(), 1);
        assert_eq!(view.files[0].display_name, "a.txt");

        // Sub-view at a boundary prefix.
        let sub = list_folder(&db, BUCKET, "docs/", false, |_| {
            unreachable!("fresh");
        })
        .unwrap();
        assert_eq!(sub.folders, ["x/"]);
        assert_eq!(sub.files[0].display_name, "readme.md");
    }

    #[test]
    fn prefix_scoped_refresh_keeps_other_prefixes_rows() {
        let db = Database::open_in_memory().unwrap();
        seeded_fresh(
            &db,
            BUCKET,
            &[
                "docs/deleted.txt",
                "docs/kept.txt",
                "other/touch-me-not.txt",
            ],
        );
        age_past_ttl(&db, BUCKET);
        list_folder(&db, BUCKET, "docs/", false, |_| {
            Ok(page(&["docs/kept.txt"], None))
        })
        .unwrap();
        let keys: Vec<String> = db
            .list_objects(BUCKET)
            .unwrap()
            .into_iter()
            .map(|r| r.original_key)
            .collect();
        // `docs/deleted.txt` dropped by the scoped replace; `other/` rows
        // untouched by another prefix's refresh.
        assert_eq!(keys, ["docs/kept.txt", "other/touch-me-not.txt"]);
    }

    #[test]
    fn like_prefix_escapes_sql_wildcards_in_verbatim_keys() {
        use crate::db::like_prefix;
        assert_eq!(like_prefix(""), "%");
        assert_eq!(like_prefix("docs/"), "docs/%");
        assert_eq!(like_prefix("a%b_c\\"), "a\\%b\\_c\\\\%");
    }

    #[test]
    fn wildcard_keys_stay_verbatim_through_prefix_queries() {
        let db = Database::open_in_memory().unwrap();
        seeded_fresh(&db, BUCKET, &["100%_report.txt", "other/x"]);
        let rows = db.list_objects_under_prefix(BUCKET, "100%_").unwrap();
        assert_eq!(
            rows.len(),
            1,
            "verbatim % / _ must not become LIKE patterns"
        );
        assert_eq!(rows[0].original_key, "100%_report.txt");
    }

    #[test]
    fn stamp_age_math_is_utc_correct() {
        let now = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(
                946_684_800 /* 2000-01-01T00:00:00Z */ + 65,
            ))
            .unwrap();
        assert_eq!(
            stamp_to_age("2000-01-01T00:01:05.000Z", now),
            Some(Duration::ZERO)
        );
        assert_eq!(
            stamp_to_age("2000-01-01T00:00:00.000Z", now),
            Some(Duration::from_secs(65))
        );
        // Leap years / month lengths through days_from_civil:
        // 1999-12-31T23:59:59.999Z → epoch 946_684_799.999; now is 65 s
        // past 2000-01-01T00:00Z (946_684_864) → 65.001 s of age.
        assert_eq!(
            stamp_to_age("1999-12-31T23:59:59.999Z", now),
            Some(Duration::from_millis(65_001))
        );
        // Clock skew (stamp in the future) counts as maximally fresh.
        assert_eq!(
            stamp_to_age("2000-01-01T00:01:06.000Z", now),
            Some(Duration::ZERO)
        );
    }
}

/// T018 tier-3 walker tests — the walk loop, cancellation, caps, and
/// honesty flags (the service-level commit/cancel behavior lives in
/// `deep_search`'s own tests).
#[cfg(test)]
mod t018_deep_walk_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    /// Pages of (key, action) pairs; continuation sentinel `next-N`. The
    /// fetch-call count is shared so tests can assert exactly how many
    /// remote calls a cancel/cap allowed.
    fn fake_pages(pages: Vec<Vec<(&'static str, Option<&'static str>)>>) -> (impl FnMut(Option<String>) -> Result<WalkPage, BrowseError>, Arc<AtomicUsize>) {
        let counter = Arc::new(AtomicUsize::new(0));
        let pages = Arc::new(pages);
        let c2 = Arc::clone(&counter);
        let closure = move |start: Option<String>| {
            c2.fetch_add(1, Ordering::Relaxed);
            let idx = match start {
                None => 0,
                Some(s) => s
                    .strip_prefix("next-")
                    .and_then(|t| t.parse::<usize>().ok())
                    .expect("fake start sentinel shape"),
            };
            if idx >= pages.len() {
                return Err(BrowseError::Listing {
                    status: None,
                    code: String::new(),
                    message: "fake fetcher overran".to_owned(),
                });
            }
            Ok(WalkPage {
                entries: pages[idx]
                    .iter()
                    .map(|(key, action)| WalkEntry {
                        key: (*key).to_owned(),
                        file_id: format!("fid-{key}"),
                        content_length: (*key).len() as u64,
                        content_sha1: format!("sha-{key}"),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                        action: (*action).map(|a| a.to_owned()),
                    })
                    .collect(),
                next_file_name: (idx + 1 < pages.len()).then(|| format!("next-{}", idx + 1)),
            })
        };
        (closure, counter)
    }

    #[test]
    fn walk_deep_counts_matches_emits_per_page_events_and_excludes_hidden() {
        let (mut fetch, calls) = fake_pages(vec![
            vec![
                ("docs/B.txt", None),
                ("Hide.txt", Some("hide")),
                ("z.txt", None),
            ],
            vec![("zzz/bear.txt", None)],
        ]);
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();

        let report = walk_deep(
            "b",
            DeepWalkLimits {
                max_pages: 100,
                hit_cap: 10,
            },
            &mut fetch,
            |event| events.push(event),
            &cancel,
        )
        .expect("walk ok");

        // Same casefold predicate tier 2 runs: "B.txt" matches "b".
        assert_eq!(
            events,
            vec![
                DeepWalkEvent {
                    pages_walked: 1,
                    objects_seen: 2,
                    page_hits: vec![search_hit_of(&WalkEntry {
                        key: "docs/B.txt".to_owned(),
                        file_id: "fid-docs/B.txt".to_owned(),
                        content_length: 10,
                        content_sha1: "sha-docs/B.txt".to_owned(),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                        action: None,
                    })],
                },
                DeepWalkEvent {
                    pages_walked: 2,
                    objects_seen: 3,
                    page_hits: vec![search_hit_of(&WalkEntry {
                        key: "zzz/bear.txt".to_owned(),
                        file_id: "fid-zzz/bear.txt".to_owned(),
                        content_length: 12,
                        content_sha1: "sha-zzz/bear.txt".to_owned(),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                        action: None,
                    })],
                },
            ]
        );
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(report.pages_walked, 2);
        assert_eq!(report.objects_seen, 3, "hide-marker excluded");
        assert_eq!(
            report
                .collected
                .iter()
                .map(|e| e.key.as_str())
                .collect::<Vec<_>>(),
            vec!["docs/B.txt", "z.txt", "zzz/bear.txt"],
            "walk order = key order; hidden never collected"
        );
        assert_eq!(
            report.hits.iter().map(|h| h.key.as_str()).collect::<Vec<_>>(),
            vec!["docs/B.txt", "zzz/bear.txt"]
        );
        assert!(!report.truncated);
        assert!(!report.cancelled);
        assert!(!report.hits_truncated);
    }

    #[test]
    fn walk_deep_cancel_stops_between_pages_and_flags_honestly() {
        let (mut fetch, calls) = fake_pages(vec![
            vec![("a1.txt", None)],
            vec![("a2.txt", None)],
            vec![("a3.txt", None)],
        ]);
        let cancel = AtomicBool::new(false);
        // Cancel the moment page 1's event fires: page 2 is still fetched,
        // page 3 never happens (the between-pages check runs first).
        let report = walk_deep(
            "a",
            DeepWalkLimits {
                max_pages: 100,
                hit_cap: 10,
            },
            &mut fetch,
            |event| {
                if event.pages_walked == 1 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            &cancel,
        )
        .expect("walk ok");

        assert_eq!(calls.load(Ordering::Relaxed), 1, "cancel seen at the next loop-top — page 2 never fetched");
        assert_eq!(report.pages_walked, 1);
        assert_eq!(report.objects_seen, 1);
        assert!(report.cancelled);
        assert!(!report.truncated, "cancel and cap are different truths");
    }

    #[test]
    fn walk_deep_declares_truncation_at_the_page_cap() {
        let (mut fetch, calls) = fake_pages(vec![
            vec![("k0.txt", None)],
            vec![("k1.txt", None)],
            vec![("k2.txt", None)],
            vec![("p3.txt", None)],
            vec![("p4.txt", None)],
        ]);
        let cancel = AtomicBool::new(false);
        let report = walk_deep(
            "k",
            DeepWalkLimits {
                max_pages: 3,
                hit_cap: 10,
            },
            &mut fetch,
            |event| {
                let _ = event;
            },
            &cancel,
        )
        .expect("walk ok");

        assert_eq!(calls.load(Ordering::Relaxed), 3);
        assert_eq!(report.pages_walked, 3);
        assert_eq!(report.objects_seen, 3);
        assert!(report.truncated);
        assert!(!report.cancelled);
    }

    #[test]
    fn walk_deep_fetch_error_propagates_mid_walk() {
        // Page 1 succeeds and promises a continuation; page 2's fetch FAILS —
        // the error crosses out untouched (no report, no partial truth),
        // while the page-1 event has already flowed to the consumer.
        let calls = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::clone(&calls);
        let mut fetch = move |start: Option<String>| -> Result<WalkPage, BrowseError> {
            c2.fetch_add(1, Ordering::Relaxed);
            match start {
                None => Ok(WalkPage {
                    entries: vec![WalkEntry {
                        key: "e0.txt".to_owned(),
                        file_id: "fid-e0".to_owned(),
                        content_length: 6,
                        content_sha1: "sha-e0".to_owned(),
                        content_type: "text/plain".to_owned(),
                        upload_timestamp: 1_797_000_000,
                        action: None,
                    }],
                    next_file_name: Some("next-1".to_owned()),
                }),
                Some(_) => Err(BrowseError::Listing {
                    status: Some(500),
                    code: "internal_error".to_owned(),
                    message: "b2 exploded".to_owned(),
                }),
            }
        };
        let cancel = AtomicBool::new(false);
        let mut saw_pages = 0u32;
        let result = walk_deep(
            "e",
            DeepWalkLimits {
                max_pages: 100,
                hit_cap: 10,
            },
            &mut fetch,
            |event| saw_pages = event.pages_walked,
            &cancel,
        );
        assert!(result.is_err(), "the failed page propagates");
        assert_eq!(saw_pages, 1, "page 1's event flowed before the failure");
        assert_eq!(calls.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn walk_deep_empty_query_walks_nothing() {
        let (mut fetch, calls) = fake_pages(vec![vec![("y.txt", None)]]);
        let cancel = AtomicBool::new(false);
        let report = walk_deep(
            "   ",
            DeepWalkLimits {
                max_pages: 10,
                hit_cap: 10,
            },
            &mut fetch,
            |event| {
                let _ = event;
            },
            &cancel,
        )
        .expect("no-op walk ok");
        assert_eq!(calls.load(Ordering::Relaxed), 0, "nothing fetched");
        assert_eq!(report.pages_walked, 0);
        assert_eq!(report.objects_seen, 0);
        assert!(report.hits.is_empty());
        assert!(!report.cancelled);
        assert!(!report.truncated);
    }

    #[test]
    fn walk_deep_hits_cap_is_declared_not_silent() {
        let (mut fetch, calls) = fake_pages(vec![vec![
            ("m1.txt", None),
            ("m2.txt", None),
            ("m3.txt", None),
        ]]);
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let report = walk_deep(
            "m",
            DeepWalkLimits {
                max_pages: 10,
                hit_cap: 2,
            },
            &mut fetch,
            |event| events.push(event),
            &cancel,
        )
        .expect("walk ok");

        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(report.hits.len(), 2);
        assert!(report.hits_truncated, "the third match is declared dropped");
        assert_eq!(events[0].page_hits.len(), 2, "page slice shows only capped hits");
    }
}
