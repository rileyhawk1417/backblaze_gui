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
