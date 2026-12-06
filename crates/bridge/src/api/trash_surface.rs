//! T028 slice 2 — the **trash surface** over [`ConnectionHandle`].
//!
//! `list_trash(bucketId)` → the live versions walk over the `trash/`
//! prefix (architecture B: trash = a key prefix + a bucket lifecycle rule;
//! nothing here invents state — every row is a wire row).
//!
//! Everything below the seam — multi-key grouping, hide-marker honesty,
//! truncation caps — lives in `app_core::trash` and is tested there
//! offline (fake fetch closures). This file is the mapping layer only.

use app_core::browse::BrowseError;
use app_core::trash::{self, TrashItem, TrashListing};

use super::app_surface::{BridgeError, ConnectionHandle};
use super::browse_surface::browse_error_to_bridge;

/// One trashed item. `head_file_id` is the newest wire row's version id
/// (restore/copy truth); `hidden` = that row is a lifecycle hide marker
/// (the trash copy self-hides ~1 day after arrival — still restores).
#[derive(Debug, Clone)]
pub struct TrashItemDto {
    pub original_key: String,
    pub head_file_id: String,
    pub head_bytes: u64,
    pub head_sha1: String,
    pub head_upload_timestamp_ms: u64,
    pub hidden: bool,
    pub row_count: u32,
}

impl From<TrashItem> for TrashItemDto {
    fn from(i: TrashItem) -> Self {
        Self {
            original_key: i.original_key,
            head_file_id: i.head_file_id,
            head_bytes: i.head_bytes,
            head_sha1: i.head_sha1,
            head_upload_timestamp_ms: i.head_upload_timestamp_ms,
            hidden: i.hidden,
            // usize → u32 walk-window bound; MAX_WALK_PAGES × PAGE_SIZE
            // rows per item is unreachable on the wire shape anyway, and
            // the honest-truncation law is carried by the listing flag.
            row_count: u32::try_from(i.row_count).unwrap_or(u32::MAX),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TrashListingDto {
    /// Wire order (key groups name-ascending, versions newest-first within
    /// each). Any UI sort is a VIEW concern.
    pub items: Vec<TrashItemDto>,
    /// The walk hit the page cap mid-prefix: the items are a visible
    /// PREFIX of the real trash — surfaced, never passed off as complete.
    pub truncated: bool,
    pub pages_walked: u32,
}

impl From<TrashListing> for TrashListingDto {
    fn from(l: TrashListing) -> Self {
        Self {
            items: l.items.into_iter().map(TrashItemDto::from).collect(),
            truncated: l.truncated,
            pages_walked: l.pages_walked,
        }
    }
}

impl ConnectionHandle {
    /// The trash listing as a live walk (no cache — trash contents change
    /// with every delete/restore/purge; the T014 freshness machinery is
    /// deliberately not reused, the T017 slice-1 decision applies here too).
    pub fn list_trash(&self, bucket_id: String) -> Result<TrashListingDto, BridgeError> {
        let listing = trash::list_trash(|start_name, start_id| {
            let page = self
                .inner
                .list_file_versions(
                    &bucket_id,
                    Some(trash::TRASH_PREFIX.to_owned()),
                    start_name,
                    start_id,
                    Some(app_core::versions::PAGE_SIZE),
                )
                .map_err(BrowseError::from)?;
            Ok(app_core::versions::VersionsPage {
                entries: page
                    .files
                    .into_iter()
                    .map(|f| app_core::versions::VersionEntry {
                        file_id: f.file_id,
                        key: f.file_name,
                        content_length: f.content_length,
                        content_sha1: f.content_sha1,
                        content_type: f.content_type,
                        upload_timestamp: f.upload_timestamp,
                        action: f.action,
                    })
                    .collect(),
                next_file_name: page.next_file_name,
                next_file_id: page.next_file_id,
            })
        })
        .map_err(browse_error_to_bridge)?;
        Ok(TrashListingDto::from(listing))
    }
}
