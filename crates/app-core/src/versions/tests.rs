//! Offline seam tests for the per-key version walk (fake fetch closures —
//! mirror of the browse.rs test style; no db, no network).

use super::*;
use crate::browse::BrowseError;

fn entry(file_id: &str, key: &str, action: Option<&str>) -> VersionEntry {
    VersionEntry {
        file_id: file_id.to_owned(),
        key: key.to_owned(),
        content_length: 42,
        content_sha1: format!("sha-{file_id}"),
        content_type: "application/octet-stream".to_owned(),
        upload_timestamp: 1_797_000_000_000,
        action: action.map(str::to_owned),
    }
}

fn page(
    entries: Vec<VersionEntry>,
    next_name: Option<&str>,
    next_id: Option<&str>,
) -> VersionsPage {
    VersionsPage {
        entries,
        next_file_name: next_name.map(str::to_owned),
        next_file_id: next_id.map(str::to_owned),
    }
}

#[test]
fn walk_collects_all_versions_in_wire_order_across_pages() {
    let mut starts: Vec<(Option<String>, Option<String>)> = Vec::new();
    let listing = list_versions_for_key("reports/q3.csv", |start_name, start_id| {
        starts.push((start_name.clone(), start_id.clone()));
        let calls = starts.len();
        match calls {
            1 => Ok(page(
                vec![
                    entry("4_v3", "reports/q3.csv", None),
                    entry("4_v2", "reports/q3.csv", None),
                ],
                Some("reports/q3.csv"),
                Some("4_v2"),
            )),
            _ => Ok(page(
                vec![
                    entry("4_v1", "reports/q3.csv", None),
                    entry("4_hid", "reports/q3.csv", Some("hide")),
                ],
                None,
                None,
            )),
        }
    })
    .unwrap();

    assert_eq!(listing.key, "reports/q3.csv");
    assert!(!listing.truncated);
    assert_eq!(listing.pages_walked, 2);
    let ids: Vec<&str> = listing.rows.iter().map(|r| r.file_id.as_str()).collect();
    assert_eq!(ids, ["4_v3", "4_v2", "4_v1", "4_hid"]); // wire order kept
    // Pagination drives BOTH cursors: start at the key, no id; then name+id.
    assert_eq!(starts[0].0.as_deref(), Some("reports/q3.csv"));
    assert_eq!(starts[0].1, None);
    assert_eq!(starts[1].0.as_deref(), Some("reports/q3.csv"));
    assert_eq!(starts[1].1.as_deref(), Some("4_v2"));
    // Wire order means newest first INSIDE the group — the walk never re-sorts.
    // (The hide row is expected LAST here because the fixture put it there;
    // its flagging is a separate test below.)
}

#[test]
fn sibling_prefix_name_stops_the_walk_without_truncation() {
    let listing = list_versions_for_key("photo.jpg", |_name, _id| {
        Ok(page(
            vec![
                entry("4_a", "photo.jpg", None),
                entry("4_b", "photo.jpg.bak", None),
            ],
            Some("photo.jpg.bak"),
            Some("4_b"),
        ))
    })
    .unwrap();

    // `photo.jpg.bak` shares the prefix but is NOT this key's — the group
    // ends on first non-match and sibling pages are never consumed.
    assert_eq!(listing.rows.len(), 1);
    assert_eq!(listing.rows[0].file_id, "4_a");
    assert!(!listing.truncated);
    assert_eq!(listing.pages_walked, 1);
}

#[test]
fn hide_marker_row_survives_flagged_as_the_delete_marker() {
    let listing = list_versions_for_key("doc.txt", |_n, _i| {
        Ok(page(
            vec![
                entry("4_hide", "doc.txt", Some("hide")),
                entry("4_up", "doc.txt", None),
                entry("4_start", "doc.txt", Some("start")),
            ],
            None,
            None,
        ))
    })
    .unwrap();

    assert_eq!(listing.rows.len(), 3);
    assert!(listing.rows[0].delete_marker);
    assert_eq!(listing.rows[0].action.as_deref(), Some("hide"));
    assert!(!listing.rows[1].delete_marker);
    // `start` rows (large-file placeholders) are data too — kept, not flagged.
    assert!(!listing.rows[2].delete_marker);
    assert_eq!(listing.rows[2].action.as_deref(), Some("start"));
    // Display name is the mapped leaf (names law), the key stays verbatim.
    assert_eq!(listing.rows[0].key, "doc.txt");
    assert_eq!(listing.rows[0].display_name, "doc.txt");
}

#[test]
fn walk_cap_reports_truncation_honestly() {
    let listing = list_versions_for_key("big.log", |_n, _i| {
        Ok(page(
            vec![entry("4_x", "big.log", None)],
            Some("big.log"),
            Some("4_x"),
        ))
    })
    .unwrap();

    // An endless matching stream hits the cap mid-group: honest prefix, never
    // silently partial.
    assert!(listing.truncated);
    assert_eq!(listing.pages_walked, MAX_WALK_PAGES);
    assert_eq!(listing.rows.len(), MAX_WALK_PAGES as usize);
}

#[test]
fn absent_key_walk_returns_empty_without_error() {
    // A stale cache row whose name vanished remotely: the walk's first (only)
    // page is already past the key — sibling rows only.
    let listing = list_versions_for_key("gone.bin", |_n, _i| {
        Ok(page(vec![entry("4_z", "gone.bin.bak", None)], None, None))
    })
    .unwrap();

    assert!(listing.rows.is_empty());
    assert!(!listing.truncated);
    assert_eq!(listing.pages_walked, 1);
}

#[test]
fn seam_errors_cross_verbatim() {
    let err = list_versions_for_key("k", |_n, _i| {
        Err::<VersionsPage, BrowseError>(BrowseError::Listing {
            status: Some(401),
            code: "expired_auth_token".to_owned(),
            message: "token expired".to_owned(),
        })
    })
    .unwrap_err();
    match err {
        BrowseError::Listing {
            status: Some(401),
            code,
            ..
        } => assert_eq!(code, "expired_auth_token"),
        other => panic!("unexpected: {other:?}"),
    }
}

// ---------------------------------------------------- T017 slice 2/3 pins
//
// The two surface verbs (restore, unhide) and the perm-delete plan freeze
// share one law family: decisions come from the LIVE walk rows, refusals
// are typed BEFORE any job exists, and sentences carry the whole reason.

fn listing_of(rows: Vec<VersionEntry>) -> VersionListing {
    VersionListing {
        key: "docs/report.txt".to_owned(),
        rows: rows
            .into_iter()
            .map(|e| VersionRow {
                display_name: crate::db::display_name_of(&e.key),
                file_id: e.file_id,
                key: e.key,
                delete_marker: e.action.as_deref() == Some("hide"),
                action: e.action,
                content_length: e.content_length,
                content_sha1: e.content_sha1,
                content_type: e.content_type,
                upload_timestamp: e.upload_timestamp,
            })
            .collect(),
        truncated: false,
        pages_walked: 1,
    }
}

fn rows_for_listing() -> Vec<VersionEntry> {
    // Newest-head-first wire order: current version, an older version, and
    // a hide marker from a user delete (each entry already 42 bytes).
    vec![
        entry("4_head", "docs/report.txt", Some("upload")),
        entry("4_old", "docs/report.txt", Some("upload")),
        entry("4_mark", "docs/report.txt", Some("hide")),
    ]
}

#[test]
fn restore_target_pins_the_named_row_for_copy() {
    let listing = listing_of(rows_for_listing());
    let row = restore_target(&listing, "4_old").unwrap();
    assert_eq!(row.file_id, "4_old");
    assert_eq!(row.content_sha1, "sha-4_old");
}

#[test]
fn restore_target_refuses_markers_and_unknown_ids_loud() {
    let listing = listing_of(rows_for_listing());
    match restore_target(&listing, "4_mark").unwrap_err() {
        RestoreReject::NotRestorable { action } => {
            assert_eq!(action, "hide");
            // The sentence names the marker kind and the fix surface.
            assert!(
                RestoreReject::NotRestorable {
                    action: "hide".to_owned()
                }
                .sentence("docs/report.txt")
                .contains("not a restorable version")
            );
        }
        other => panic!("unexpected: {other:?}"),
    }
    assert_eq!(
        restore_target(&listing, "4_absent"),
        Err(RestoreReject::NoSuchVersion)
    );
    assert!(
        RestoreReject::NoSuchVersion
            .sentence("docs/report.txt")
            .contains("may have moved")
    );
}

#[test]
fn restore_target_refuses_versions_over_the_copy_ceiling() {
    let mut rows = rows_for_listing();
    rows[0].content_length = MAX_COPY_FILE_BYTES + 1;
    let listing = listing_of(rows);
    match restore_target(&listing, "4_head").unwrap_err() {
        RestoreReject::TooLargeForServerSideCopy { bytes } => {
            assert_eq!(bytes, MAX_COPY_FILE_BYTES + 1);
        }
        other => panic!("unexpected: {other:?}"),
    }
    // Exactly at the ceiling still rides b2_copy_file (<=, decimal 5 GB).
    let mut rows = rows_for_listing();
    rows[0].content_length = MAX_COPY_FILE_BYTES;
    let listing = listing_of(rows);
    assert!(restore_target(&listing, "4_head").is_ok());
}

#[test]
fn unhide_target_needs_a_delete_marker_as_newest_row() {
    let listing = listing_of(rows_for_listing());
    assert_eq!(unhide_target(&listing), Err(UnhideReject::NotHidden));

    // The deleted-file stack: the marker IS the newest row.
    let rows = vec![
        entry("4_mark", "docs/report.txt", Some("hide")),
        entry("4_old", "docs/report.txt", Some("upload")),
    ];
    let listing = listing_of(rows);
    let marker = unhide_target(&listing).unwrap();
    assert_eq!(marker.file_id, "4_mark");
    assert!(marker.delete_marker);
    assert!(
        UnhideReject::NotHidden
            .sentence("docs/report.txt")
            .contains("not hidden")
    );
}

#[test]
fn perm_delete_plan_freezes_whole_stack_and_refuses_partial() {
    let listing = listing_of(rows_for_listing());
    let rows = perm_delete_targets(&listing).unwrap();
    assert_eq!(rows.len(), 3, "markers ride along for a full delete");

    let mut truncated = listing_of(rows_for_listing());
    truncated.truncated = true;
    assert_eq!(
        perm_delete_targets(&truncated),
        Err(PermDeleteReject::WalkIncomplete)
    );
    assert!(
        PermDeleteReject::WalkIncomplete
            .sentence("docs/report.txt")
            .contains("partial")
    );

    let empty = listing_of(vec![]);
    assert_eq!(
        perm_delete_targets(&empty),
        Err(PermDeleteReject::EmptyWalk)
    );
}
