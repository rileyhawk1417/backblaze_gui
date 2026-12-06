//! T028 slice 2 — the trash: a versions walk over the `trash/` prefix.
//!
//! Architecture B (locked 2026-12-06): deletes-to-trash park a server-side
//! COPY under `trash/<key>` and a per-bucket lifecycle rule purges it —
//! so the trash is just a key-prefix on the ordinary versions wire.
//! `b2_list_file_versions` with `prefix: "trash/"` scopes the walk; all
//! keys under the prefix come back grouped (name-ascending, versions
//! newest-first within each group). THIS walk is over many keys — unlike
//! [`crate::versions::list_versions_for_key`], a sibling-prefix name is
//! NOT the end of the walk, it is the next trash item's start.
//!
//! Laws:
//! - Hide markers are DATA everywhere (T017 slice-1 law): a trash key
//!   whose newest row is `action: "hide"` still lists, flagged `hidden`
//!   (the lifecycle rule auto-hides trash copies ~1 day after arrival).
//! - Honest truncation: hitting the page cap reports `truncated: true`
//!   — the recycle view may then refuse destructive verbs on half-seen
//!   trash (the slice-3 verbs decide loudly, never silently partial).
//! - Wire order preserved; any UI sort of trash rows is a VIEW concern.

use crate::browse::{BrowseError, MAX_WALK_PAGES};
use crate::versions::VersionsPage;

/// The trash prefix — one const, no drift (verbs + walker + UI share it).
pub const TRASH_PREFIX: &str = "trash/";

/// `<orig>` → `trash/<orig>`.
pub fn trash_key_for(original: &str) -> String {
    format!("{TRASH_PREFIX}{original}")
}

/// `trash/<orig>` → Some(`<orig>`); anything outside the prefix → None.
pub fn original_key_of(trash_key: &str) -> Option<&str> {
    trash_key.strip_prefix(TRASH_PREFIX)
}

/// The head of ONE trashed key (its newest wire row) + stack honesty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashItem {
    /// The ORIGINAL key — `trash/<key>` minus [`TRASH_PREFIX`].
    pub original_key: String,
    /// Head version id (restore/copy-by-version truth — verbatim wire).
    pub head_file_id: String,
    pub head_bytes: u64,
    pub head_sha1: String,
    /// Newest row's upload ms — the trash-entry proxy (≈, never exact).
    pub head_upload_timestamp_ms: u64,
    /// Newest row is `action: "hide"` — the lifecycle rule hid it.
    pub hidden: bool,
    /// Total versions under `trash/<orig>` in the walked window (head +
    /// older copies; hide markers count as rows).
    pub row_count: usize,
}

/// The trash listing: wire order (groups name-ascending, versions
/// newest-first within each group).
#[derive(Clone, Debug, PartialEq)]
pub struct TrashListing {
    pub items: Vec<TrashItem>,
    /// The walk hit [`MAX_WALK_PAGES`] mid-prefix: `items` is a prefix of
    /// the real trash (never silently partial).
    pub truncated: bool,
    pub pages_walked: u32,
}

/// Walk the whole trash prefix through the `fetch` seam (the connection
/// facade supplies it shell-side; tests supply closures). A fresh key name
/// starts the NEXT item; a same-key row folds into the CURRENT item.
/// Wire order preserved; sibling-prefix names are items, not stop marks.
pub fn list_trash<F>(mut fetch: F) -> Result<TrashListing, BrowseError>
where
    F: FnMut(Option<String>, Option<String>) -> Result<VersionsPage, BrowseError>,
{
    let mut items: Vec<TrashItem> = Vec::new();
    let mut truncated = false;
    let mut pages_walked: u32 = 0;
    let mut next_name = Some(String::from(TRASH_PREFIX));
    let mut next_id: Option<String> = None;

    loop {
        if pages_walked == MAX_WALK_PAGES {
            truncated = true;
            break;
        }
        let page = fetch(next_name.clone(), next_id.take())?;
        pages_walked += 1;
        for e in page.entries {
            let Some(original) = original_key_of(&e.key) else {
                // A row outside the trash prefix cannot appear under the
                // prefix-scoped query — treat as wire noise, keep walking.
                continue;
            };
            if !items.is_empty()
                && e.key == format!("{TRASH_PREFIX}{}", items.last().unwrap().original_key)
            {
                // Same key: fold into the current item (head stays newest).
                items.last_mut().unwrap().row_count += 1;
                continue;
            }
            items.push(TrashItem {
                original_key: original.to_owned(),
                head_file_id: e.file_id,
                head_bytes: e.content_length,
                head_sha1: e.content_sha1,
                head_upload_timestamp_ms: e.upload_timestamp,
                hidden: e.action.as_deref() == Some("hide"),
                row_count: 1,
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

    Ok(TrashListing {
        items,
        truncated,
        pages_walked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::versions::VersionEntry;

    fn entry(id: &str, key: &str, ts: u64, action: Option<&str>) -> VersionEntry {
        VersionEntry {
            file_id: id.into(),
            key: key.into(),
            content_length: 100,
            content_sha1: "abc".into(),
            content_type: "text/plain".into(),
            upload_timestamp: ts,
            action: action.map(String::from),
        }
    }

    fn page(entries: Vec<VersionEntry>, next: Option<&str>) -> VersionsPage {
        VersionsPage {
            entries,
            next_file_name: next.map(String::from),
            next_file_id: None,
        }
    }

    #[test]
    fn trash_key_rules_round_trip() {
        assert_eq!(trash_key_for("docs/a.txt"), "trash/docs/a.txt");
        assert_eq!(original_key_of("trash/docs/a.txt").unwrap(), "docs/a.txt");
        // Outside the prefix: None, never a mangled "original".
        assert_eq!(original_key_of("docs/plain.txt"), None);
        assert_eq!(original_key_of("trashy/foo"), None);
    }

    /// Two keys (one with 2 versions), newest-first groups, wire order
    /// out; the head row is the item's FIRST row.
    #[test]
    fn walk_groups_keys_and_keeps_wire_order() {
        let listing = list_trash(|_n, _id| {
            Ok(page(
                vec![
                    entry("f2", "trash/b.bin", 20, None),
                    entry("f1", "trash/b.bin", 10, None),
                    entry("f3", "trash/a.txt", 30, None),
                ],
                None,
            ))
        })
        .expect("walk");
        assert!(!listing.truncated);
        assert_eq!(listing.pages_walked, 1);
        assert_eq!(listing.items.len(), 2);
        // Name-ascending groups on the wire: b.bin arrives first.
        let (b, a) = (&listing.items[0], &listing.items[1]);
        assert_eq!(b.original_key, "b.bin");
        assert_eq!(b.head_file_id, "f2", "head = newest row");
        assert_eq!(b.row_count, 2, "older version folded in, not duped");
        assert!(!b.hidden);
        assert_eq!(a.original_key, "a.txt");
        assert_eq!(a.row_count, 1);
    }

    /// Hide-marker heads are honest rows: hidden=true, still listed.
    #[test]
    fn walk_lists_hidden_trash_heads_honestly() {
        let listing = list_trash(|_n, _id| {
            Ok(page(
                vec![entry("f4", "trash/a.txt", 30, Some("hide"))],
                None,
            ))
        })
        .expect("walk");
        assert_eq!(listing.items.len(), 1);
        assert!(listing.items[0].hidden);
        assert_eq!(listing.items[0].head_file_id, "f4");
    }

    /// Cursor continuation + the truncation law (page cap mid-prefix).
    #[test]
    fn walk_follows_cursors_and_reports_truncation() {
        let mut calls = 0u32;
        let listing = list_trash(|n, _id| {
            calls += 1;
            match calls {
                1 => {
                    assert_eq!(
                        n.as_deref(),
                        Some(TRASH_PREFIX),
                        "walk starts at the prefix"
                    );
                    Ok(page(
                        vec![entry("f1", "trash/a.txt", 10, None)],
                        Some("trash/b.txt"),
                    ))
                }
                _ => Ok(page(vec![entry("f2", "trash/b.txt", 20, None)], None)),
            }
        })
        .expect("walk");
        assert_eq!(listing.items.len(), 2);
        assert_eq!(listing.pages_walked, 2);

        let mut calls = 0;
        let result = list_trash(|_n, _id| {
            calls += 1;
            Ok(page(
                vec![entry("f1", "trash/a.txt", 10, None)],
                Some("trash/never.exhausted"),
            ))
        })
        .expect("walk runs");
        assert!(result.truncated, "page cap → truncated:true");
        assert_eq!(calls as u32, MAX_WALK_PAGES);
    }
}
