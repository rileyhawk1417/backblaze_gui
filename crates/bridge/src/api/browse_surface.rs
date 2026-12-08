//! T014 slice 1 — the browse **data surface** (shell-only; the UI page waits
//! for the user design pass). One op over [`ConnectionHandle`]:
//!
//! `list_folder(bucketId, prefix, forceRefresh)` → the cached folder listing
//! when fresh (TTL 60 s), else a paged remote walk whose replace-write also
//! refreshes the cache. Everything below the seam — freshness rules, folder
//! slicing (folders are key-prefixes), hide-marker filtering, pagination
//! caps, verbatim-key storage — lives in `app-core::browse` and is tested
//! there offline (fake fetch closures). This file is the mapping layer only:
//! wire DTO shapes obey the standing laws (no core types leak, `u64` numbers
//! law, sealed error taxonomy).

use app_core::browse::{self, BrowseError, FileEntry, FolderListing};
use app_core::db::shared_db;

use super::app_surface::{BridgeError, ConnectionHandle};

/// Leaf file row. `key` is the verbatim remote key (transfer truth);
/// `displayName` is the mapped NFC/Windows-safe leaf for UI — mapping is
/// display-side only and never feeds back into stored keys.
#[derive(Debug, Clone)]
pub struct FileEntryDto {
    pub key: String,
    pub display_name: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
}

impl From<FileEntry> for FileEntryDto {
    fn from(e: FileEntry) -> Self {
        Self {
            key: e.key,
            display_name: e.display_name,
            file_id: e.file_id,
            content_length: e.content_length,
            content_sha1: e.content_sha1,
            content_type: e.content_type,
            upload_timestamp: e.upload_timestamp,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FolderListingDto {
    pub prefix: String,
    /// Child folder names (prefix-relative, trailing `/`), sorted.
    pub folders: Vec<String>,
    /// Leaf files, cache order (key-sorted).
    pub files: Vec<FileEntryDto>,
    /// Served from the cache without a remote walk (listing was fresh).
    pub from_cache: bool,
    /// The walk hit the page cap: this listing is a visible PREFIX of the
    /// real one — the UI must surface it, never pass truncation off as
    /// completeness.
    pub truncated: bool,
    /// Remote pages the walk consumed (0 when served from cache).
    pub pages_walked: u32,
}

impl From<FolderListing> for FolderListingDto {
    fn from(v: FolderListing) -> Self {
        Self {
            prefix: v.prefix,
            folders: v.folders,
            files: v.files.into_iter().map(FileEntryDto::from).collect(),
            from_cache: v.from_cache,
            truncated: v.truncated,
            pages_walked: v.pages_walked,
        }
    }
}

impl From<BrowseError> for BridgeError {
    fn from(e: BrowseError) -> Self {
        browse_error_to_bridge(e)
    }
}

/// The T014 error rebuild, single-sourced: Listing+status → B2, status-less
/// → Transport/InvalidResponse (empty code = transport, else invalid wire),
/// Db → Local. Local carries nothing b2-shaped. Reused by the versions
/// surface (T017) which walks through the same [`BrowseError`] taxonomy.
pub(crate) fn browse_error_to_bridge(e: BrowseError) -> BridgeError {
    match e {
        BrowseError::Db(m) => BridgeError::Local { message: m },
        BrowseError::Listing {
            status: Some(status),
            code,
            message,
        } => BridgeError::B2 {
            status,
            code,
            message,
            retry_after: None,
        },
        BrowseError::Listing {
            status: None,
            ref code,
            ref message,
        } => {
            if code.is_empty() {
                BridgeError::Transport {
                    message: message.clone(),
                }
            } else {
                BridgeError::InvalidResponse {
                    what: message.clone(),
                }
            }
        }
    }
}

/// T018 tier-2 search — one matched object over the bucket's cached keys.
/// Same verbatim-key law as [`FileEntryDto`]: `key` is remote truth,
/// `display_name` is the mapped leaf for UI only. sha1 is dropped: search
/// results never digest-match.
#[derive(Debug, Clone)]
pub struct SearchHitDto {
    pub key: String,
    pub display_name: String,
    pub file_id: String,
    pub content_length: u64,
    pub content_type: String,
    pub upload_timestamp: u64,
}

/// T018 tier-2 search answer — bucket-wide substring match over the LOCAL
/// cache (instant, never a remote touch). Honesty is carried in-band:
/// `cacheAgeSecs = None` means the bucket has never been walked (empty
/// results mean nothing, not "not found"), and `truncated` is declared
/// when more cached keys also matched. Tier 3 (deep walk + progress +
/// cancel) lives in a later slice — never fake completeness here.
#[derive(Debug, Clone)]
pub struct CachedSearchDto {
    pub bucket_id: String,
    pub query: String,
    pub hits: Vec<SearchHitDto>,
    pub truncated: bool,
    /// Age of the bucket's listing stamp (seconds), or `None` when the
    /// bucket has never been listed.
    pub cache_age_secs: Option<u64>,
}

impl From<app_core::search::SearchHit> for SearchHitDto {
    fn from(h: app_core::search::SearchHit) -> Self {
        Self {
            key: h.key,
            display_name: h.display_name,
            file_id: h.file_id,
            content_length: h.content_length,
            content_type: h.content_type,
            upload_timestamp: h.upload_timestamp,
        }
    }
}

impl From<app_core::search::CachedSearch> for CachedSearchDto {
    fn from(s: app_core::search::CachedSearch) -> Self {
        Self {
            bucket_id: s.bucket_id,
            query: s.query,
            hits: s.hits.into_iter().map(SearchHitDto::from).collect(),
            truncated: s.truncated,
            cache_age_secs: s.cache_age_secs,
        }
    }
}

impl ConnectionHandle {
    /// T018 tier-2 search: instant, cache-only substring match across one
    /// bucket's cached keys. `query` is matched case-insensitively (full
    /// Unicode casefold); a whitespace-only query answers empty. The ONLY
    /// dependency is the local db — an offline db is a complete answer,
    /// tier 3's deep walk does not exist yet in this slice and must never
    /// be implied by an empty result here.
    pub fn search_bucket_cached(
        &self,
        bucket_id: String,
        query: String,
    ) -> Result<CachedSearchDto, BridgeError> {
        let result = shared_db().with(|db| app_core::search::search_cached(db, &bucket_id, &query));
        let out = result.map_err(|e| match e {
            app_core::db::DbAccessError::Inner(inner) => browse_error_to_bridge(inner),
            other => BridgeError::Local {
                message: other.to_string(),
            },
        })?;
        Ok(CachedSearchDto::from(out))
    }
}

impl ConnectionHandle {
    /// One folder view of one bucket, per the T014 freshness rules:
    ///
    /// - `prefix` sits on a `/` boundary (`""` = bucket root, `"docs/"`).
    ///   Non-boundary prefixes are undefined — the build law for every UI
    ///   is to append `/` before descending.
    /// - `force_refresh = false` still walks when the cached listing is
    ///   staler than `LISTING_TTL` (auto-refresh-on-stale); a fresh cache is
    ///   served as-is. `true` walks unconditionally (explicit refresh).
    /// - The walk (≤ `MAX_WALK_PAGES` × `PAGE_SIZE` = 50×1000 keys) replaces
    ///   the cached rows under the prefix in one transaction and drops
    ///   remote-deleted keys + soft-hidden names (`action: "hide"`).
    pub fn list_folder(
        &self,
        bucket_id: String,
        prefix: String,
        force_refresh: bool,
    ) -> Result<FolderListingDto, BridgeError> {
        let prefix_for_fetch = prefix.clone();
        let result = shared_db().with(|db| {
            browse::list_folder(db, &bucket_id, &prefix, force_refresh, |start| {
                let listing = self
                    .inner
                    .list_files(
                        &bucket_id,
                        Some(prefix_for_fetch.clone()),
                        start,
                        Some(browse::PAGE_SIZE),
                    )
                    .map_err(BrowseError::from)?;
                Ok(browse::WalkPage {
                    entries: listing
                        .files
                        .into_iter()
                        .map(|f| browse::WalkEntry {
                            key: f.file_name,
                            file_id: f.file_id,
                            content_length: f.content_length,
                            content_sha1: f.content_sha1,
                            content_type: f.content_type,
                            upload_timestamp: f.upload_timestamp,
                            // `FileInfo.action` is the only hide-marker
                            // tell on `b2_list_file_names` receipts.
                            action: f.action,
                        })
                        .collect(),
                    next_file_name: listing.next_file_name,
                })
            })
        });
        // Open/poison failures are infrastructure (Local); the closure's
        // BrowseError rebuilds the T007 taxonomy through the shared mapper.
        let view = result.map_err(|e| match e {
            app_core::db::DbAccessError::Inner(inner) => browse_error_to_bridge(inner),
            other => BridgeError::Local {
                message: other.to_string(),
            },
        })?;
        Ok(FolderListingDto::from(view))
    }
}

#[cfg(test)]
mod t018_search_tests {
    use super::*;

    fn hit(key: &str) -> app_core::search::SearchHit {
        app_core::search::SearchHit {
            key: key.to_owned(),
            display_name: "mapped".to_owned(),
            file_id: format!("fid-{key}"),
            content_length: key.len() as u64,
            content_type: "text/plain".to_owned(),
            upload_timestamp: 1_760_000_000,
        }
    }

    #[test]
    fn cached_search_dtos_mirror_core_field_for_field() {
        let core = app_core::search::CachedSearch {
            bucket_id: "bkt-1".to_owned(),
            query: "log".to_owned(),
            hits: vec![hit("a/log.txt"), hit("b/log.txt")],
            truncated: true,
            cache_age_secs: Some(12_345),
        };
        let dto = CachedSearchDto::from(core);
        assert_eq!(dto.bucket_id, "bkt-1");
        assert_eq!(dto.query, "log");
        assert_eq!(dto.hits.len(), 2);
        assert_eq!(dto.hits[0].key, "a/log.txt");
        assert_eq!(dto.hits[0].display_name, "mapped");
        assert_eq!(dto.hits[0].content_length, 9);
        assert_eq!(dto.hits[0].upload_timestamp, 1_760_000_000);
        assert!(dto.truncated);
        assert_eq!(dto.cache_age_secs, Some(12_345));
    }

    #[test]
    fn never_listed_cache_stamp_crosses_as_none() {
        let core = app_core::search::CachedSearch {
            bucket_id: "bkt-2".to_owned(),
            query: String::new(),
            hits: Vec::new(),
            truncated: false,
            cache_age_secs: None,
        };
        let dto = CachedSearchDto::from(core);
        assert!(dto.hits.is_empty());
        assert!(dto.cache_age_secs.is_none(), "None = never walked, not 0");
    }
}
