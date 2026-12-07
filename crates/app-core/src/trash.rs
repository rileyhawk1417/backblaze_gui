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
use b2_client::types::buckets::LifecycleRule;

/// The trash prefix — one const, no drift (verbs + walker + UI share it).
pub const TRASH_PREFIX: &str = "trash/";

/// The trash rule's hide leg — trash copies self-hide ~1 day after they
/// arrive (wire law slice 1: the parked copy must stop being the visible
/// key or it shadows every restore).
pub const TRASH_HIDE_DAYS: u32 = 1;

/// The trash rule's purge leg — hidden trash copies delete this many days
/// after hiding. The T028 fixture value (live roundtrip + design law;
/// the UI wording is "purged ≈" never exact — B2 evaluates periodically).
pub const TRASH_PURGE_DAYS_AFTER_HIDE: u32 = 7;

/// `<orig>` → `trash/<orig>`.
pub fn trash_key_for(original: &str) -> String {
    format!("{TRASH_PREFIX}{original}")
}

/// `trash/<orig>` → Some(`<orig>`); anything outside the prefix → None.
pub fn original_key_of(trash_key: &str) -> Option<&str> {
    trash_key.strip_prefix(TRASH_PREFIX)
}

/// Full trash-copy lifetime ≈ hide leg + purge leg (UI deadline math:
/// trashed ts + window days ≈ the purge date, never guaranteed).
pub fn recycle_window_days() -> u32 {
    TRASH_HIDE_DAYS + TRASH_PURGE_DAYS_AFTER_HIDE
}

/// The observed trash rule on a bucket's rule list: `Some(purge days)`
/// when exactly our trash-prefix rule is present, None when off.
/// Other-rule prefixes are someone else's settings — never touched.
pub fn observed_recycle_days(rules: &[LifecycleRule]) -> Option<u32> {
    rules
        .iter()
        .find(|r| r.file_name_prefix == TRASH_PREFIX)
        .map(|r| r.days_from_hiding_to_deleting)
}

/// The NEXT rule list when the user flips the recycle toggle: keep every
/// non-trash rule exactly as-is, and add/replace/remove ONLY our
/// trash-prefix rule. (The wire law slice 1: the update always sends a
/// present array — ABSENT would leave the rules unchanged.)
pub fn next_lifecycle_rules(existing: &[LifecycleRule], enabled: bool) -> Vec<LifecycleRule> {
    let mut next: Vec<LifecycleRule> = existing
        .iter()
        .filter(|r| r.file_name_prefix != TRASH_PREFIX)
        .cloned()
        .collect();
    if enabled {
        next.push(LifecycleRule::trash(TRASH_PURGE_DAYS_AFTER_HIDE));
    }
    next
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
    /// T028 slice 4: rule derivation — flip-off removes ONLY the trash
    /// rule; flip-on adds it; never touches other prefixes' rules.
    #[test]
    fn next_rules_keeps_others_and_swaps_only_trash() {
        let other = LifecycleRule {
            file_name_prefix: "logs/".into(),
            days_from_uploading_to_hiding: 3,
            days_from_hiding_to_deleting: 30,
        };
        let trash_rule = LifecycleRule::trash(TRASH_PURGE_DAYS_AFTER_HIDE);

        // On over a rule set that already carries a (stale) trash rule:
        // the trash rule is REPLACED (count stays), the other stays.
        let on = next_lifecycle_rules(&[other.clone(), trash_rule.clone()], true);
        assert_eq!(on.len(), 2);
        assert_eq!(
            observed_recycle_days(&on),
            Some(TRASH_PURGE_DAYS_AFTER_HIDE)
        );
        assert_eq!(
            on.iter().find(|r| r.file_name_prefix == "logs/"),
            Some(&other)
        );

        // Off over the same set: the trash rule is REMOVED, the other stays.
        let off = next_lifecycle_rules(&[other.clone(), trash_rule], false);
        assert_eq!(off.len(), 1);
        assert_eq!(observed_recycle_days(&off), None);
        assert_eq!(off[0], other);

        // On over an empty set: exactly one rule — our trash rule.
        let fresh = next_lifecycle_rules(&[], true);
        assert_eq!(
            fresh,
            vec![LifecycleRule::trash(TRASH_PURGE_DAYS_AFTER_HIDE)]
        );
    }

    /// T028 slice 4: observation — our prefix's purge leg is the answer;
    /// a bucket with rules but no trash rule is OFF, not None-as-error.
    #[test]
    fn observed_days_reads_the_trash_prefix_rule() {
        assert_eq!(observed_recycle_days(&[LifecycleRule::trash(7)]), Some(7));
        assert_eq!(observed_recycle_days(&[]), None);
        let other = LifecycleRule {
            file_name_prefix: "archives/".into(),
            days_from_uploading_to_hiding: 0,
            days_from_hiding_to_deleting: 90,
        };
        assert_eq!(observed_recycle_days(&[other]), None);
    }

    /// The window law the UI deadline math rides: hide + purge legs, and
    /// the fixture const matches LifecycleRule::trash's own shape.
    #[test]
    fn window_is_hide_plus_purge() {
        assert_eq!(
            recycle_window_days(),
            TRASH_HIDE_DAYS + TRASH_PURGE_DAYS_AFTER_HIDE
        );
        let rule = LifecycleRule::trash(TRASH_PURGE_DAYS_AFTER_HIDE);
        assert_eq!(rule.days_from_uploading_to_hiding, TRASH_HIDE_DAYS);
        assert_eq!(rule.file_name_prefix, TRASH_PREFIX);
    }
}
