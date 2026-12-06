//! T017 slice 1 — the **version history surface** (shell-only; the UI panel
//! waits for the user design pass). One op over [`ConnectionHandle`]:
//!
//! `list_file_versions(bucketId, key)` → the key's full version stack from a
//! LIVE remote walk (no cache — slice-1 decision recorded in
//! `app_core::versions`; version stacks change with every upload/copy/delete,
//! so the T014 freshness machinery is deliberately not reused here).
//!
//! Everything below the seam — group-by-name walk laws, sibling-prefix
//! stopping, hide-marker survival, truncation caps — lives in
//! `app_core::versions` and is tested there offline (fake fetch closures).
//! This file is the mapping layer only, plus the capability gate: when the
//! app build disables `version_management` the backend refuses loud (the
//! T017 done-condition wants hide + refuse, not silent success).

use app_core::browse::BrowseError;
use app_core::versions::{self, VersionListing, VersionRow};

use super::app_surface::{BridgeError, ConnectionHandle, get_app_capabilities};
use super::browse_surface::browse_error_to_bridge;

/// One version row. `key` is the verbatim remote key (restore/delete truth);
/// `displayName` is the mapped UI leaf; `action` is the wire verb verbatim
/// (`upload` / `hide` / `start`) — the panel renders it, never guesses.
#[derive(Debug, Clone)]
pub struct VersionRowDto {
    pub file_id: String,
    pub key: String,
    pub display_name: String,
    /// True for the name's current delete marker (`action: "hide"`).
    pub delete_marker: bool,
    pub action: Option<String>,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
}

impl From<VersionRow> for VersionRowDto {
    fn from(r: VersionRow) -> Self {
        Self {
            file_id: r.file_id,
            key: r.key,
            display_name: r.display_name,
            delete_marker: r.delete_marker,
            action: r.action,
            content_length: r.content_length,
            content_sha1: r.content_sha1,
            content_type: r.content_type,
            upload_timestamp: r.upload_timestamp,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VersionListingDto {
    /// The exact key the history is for (verbatim).
    pub key: String,
    /// Wire-ordered rows (b2's newest-first within the group; NOT re-sorted).
    pub rows: Vec<VersionRowDto>,
    /// The walk hit the page cap mid-group: the rows are a visible PREFIX of
    /// the real history — the UI must surface it, never pass it off as the
    /// full stack.
    pub truncated: bool,
    pub pages_walked: u32,
}

impl From<VersionListing> for VersionListingDto {
    fn from(v: VersionListing) -> Self {
        Self {
            key: v.key,
            rows: v.rows.into_iter().map(VersionRowDto::from).collect(),
            truncated: v.truncated,
            pages_walked: v.pages_walked,
        }
    }
}

impl ConnectionHandle {
    /// One key's version history, walked live.
    ///
    /// - `key` must be the verbatim remote key (transfer truth, never a
    ///   display name — the names law applies to display only).
    /// - Capability-gated: a build with `version_management` off gets a loud
    ///   refusal, not an empty listing (T017: hide + refuse).
    /// - ≤ [`versions::MAX_WALK_PAGES`] × [`versions::PAGE_SIZE`] rows per
    ///   walk; the cap reports `truncated` honestly.
    pub fn list_file_versions(
        &self,
        bucket_id: String,
        key: String,
    ) -> Result<VersionListingDto, BridgeError> {
        if !get_app_capabilities().version_management {
            return Err(BridgeError::Local {
                message: "version history is disabled in this build \
                          (version_management capability is off)"
                    .to_owned(),
            });
        }
        let key_for_fetch = key.clone();
        let listing = versions::list_versions_for_key(&key, |start_name, start_id| {
            let resp = self
                .inner
                .list_file_versions(
                    &bucket_id,
                    Some(key_for_fetch.clone()),
                    start_name,
                    start_id,
                    Some(versions::PAGE_SIZE),
                )
                .map_err(BrowseError::from)?;
            Ok(versions::VersionsPage {
                entries: resp
                    .files
                    .into_iter()
                    .map(|f| versions::VersionEntry {
                        file_id: f.file_id,
                        key: f.file_name,
                        content_length: f.content_length,
                        content_sha1: f.content_sha1,
                        content_type: f.content_type,
                        upload_timestamp: f.upload_timestamp,
                        // `FileInfo.action` is the delete-marker AND the
                        // large-file `start` tell on versions receipts.
                        action: f.action,
                    })
                    .collect(),
                next_file_name: resp.next_file_name,
                next_file_id: resp.next_file_id,
            })
        })
        .map_err(browse_error_to_bridge)?;
        Ok(VersionListingDto::from(listing))
    }
}
