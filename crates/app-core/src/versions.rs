//! T017 slice 1 — version history per key (LIVE remote walk; no cache).
//!
//! Slice-1 decision (recorded in the task doc): the versions panel walks the
//! wire per open — version stacks change with every upload/copy/delete, so
//! the T014 freshness/TTL machinery is not reused here. A cached-versions
//! treatment stays a design-pass question, not a slice-1 assumption.
//!
//! Laws:
//! - `b2_list_file_versions` sorts rows by name, versions of one name grouped
//!   contiguously (newest first within the group). Walking with
//!   `prefix = <the key>` and `start_file_name = <the key>` puts the walk AT
//!   the group; the FIRST row whose name differs ends it — anything still
//!   coming is a prefix-sharing sibling (`key.bak` after `key`), never part
//!   of the history. (The prefix filter is not an exact-name filter.)
//! - Hide marker = a row with `action: "hide"`: the delete marker on the
//!   name. For version history it is DATA, not noise — the row survives and
//!   is flagged `delete_marker` (the browse view's hide filter does not
//!   apply here; §11 honesty beats cosmetics).
//! - The same honest-truncation law as T014: hitting the page cap reports
//!   `truncated: true`, never silently partial ([`MAX_WALK_PAGES`], reused).

use crate::browse::{BrowseError, MAX_WALK_PAGES};
use crate::db::display_name_of;

/// Re-exported so callers (bridge walk, tests) page with the same size law
/// the browse walk uses — one const, no drift.
pub use crate::browse::PAGE_SIZE;

/// One version row as the wire yielded it (`action` mirrors the wire: the
/// delete-marker tell AND the large-file `start` rows need it verbatim).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionEntry {
    pub file_id: String,
    pub key: String,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
    pub action: Option<String>,
}

/// One fetch page (the seam's return shape — mirror of the
/// `b2_list_file_versions` pagination fields; versions paginate with TWO
/// cursors because names repeat).
#[derive(Clone, Debug)]
pub struct VersionsPage {
    pub entries: Vec<VersionEntry>,
    pub next_file_name: Option<String>,
    pub next_file_id: Option<String>,
}

/// One row of a key's history. `key` is verbatim (restore/delete truth);
/// `display_name` is the mapped UI leaf (names law — display-side only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionRow {
    pub file_id: String,
    pub key: String,
    pub display_name: String,
    /// True for `action: "hide"` — the name's current delete marker.
    pub delete_marker: bool,
    /// The wire `action` verbatim (`upload` usually, `hide`, `start`).
    pub action: Option<String>,
    pub content_length: u64,
    pub content_sha1: String,
    pub content_type: String,
    pub upload_timestamp: u64,
}

/// A key's version history: wire-ordered rows (newest version first within
/// the group — b2's order, kept for the UI unsorted so the panel shows
/// remote truth, not a local re-sort).
#[derive(Clone, Debug, PartialEq)]
pub struct VersionListing {
    /// The exact key this history is for (verbatim).
    pub key: String,
    pub rows: Vec<VersionRow>,
    /// The walk hit [`MAX_WALK_PAGES`] mid-group: the returned rows are a
    /// prefix of the real history (never silently partial).
    pub truncated: bool,
    pub pages_walked: u32,
}

/// Walk one key's full version history through the `fetch` seam (the
/// Connection facade supplies it shell-side; tests supply closures).
/// Wire order preserved; sibling-prefix names are excluded, not errors.
pub fn list_versions_for_key<F>(key: &str, mut fetch: F) -> Result<VersionListing, BrowseError>
where
    F: FnMut(Option<String>, Option<String>) -> Result<VersionsPage, BrowseError>,
{
    let mut rows: Vec<VersionRow> = Vec::new();
    let mut truncated = false;
    let mut pages_walked: u32 = 0;
    let mut next_name = Some(key.to_owned());
    let mut next_id: Option<String> = None;

    loop {
        if pages_walked == MAX_WALK_PAGES {
            truncated = true;
            break;
        }
        let page = fetch(next_name.clone(), next_id.take())?;
        pages_walked += 1;
        for e in page.entries {
            if e.key != key {
                // Name-ascending wire: the group is complete; everything
                // still coming belongs to a longer key that shares the
                // prefix. Stop — do NOT consume sibling pages.
                return Ok(VersionListing {
                    key: key.to_owned(),
                    rows,
                    truncated,
                    pages_walked,
                });
            }
            let delete_marker = e.action.as_deref() == Some("hide");
            rows.push(VersionRow {
                display_name: display_name_of(&e.key),
                file_id: e.file_id,
                key: e.key,
                delete_marker,
                action: e.action,
                content_length: e.content_length,
                content_sha1: e.content_sha1,
                content_type: e.content_type,
                upload_timestamp: e.upload_timestamp,
            });
        }
        match page.next_file_name {
            Some(n) => {
                next_name = Some(n);
                next_id = page.next_file_id;
            }
            None => break,
        }
    }

    Ok(VersionListing {
        key: key.to_owned(),
        rows,
        truncated,
        pages_walked,
    })
}

#[cfg(test)]
mod tests;
