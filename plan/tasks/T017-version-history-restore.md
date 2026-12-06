# T017 — Version history, restore, permanent delete

- **Status:** `in-progress` — slice 1 landed (versions live-walk data layer + bridge surface)
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md), [T007](T007-client-auth-session-core-calls.md) — version listing + delete-version calls

## Goal

Users view historical versions, restore previous ones, and permanently delete where authorized — semantics per the D5 verification (plan §9 advanced list).

## Approach

- Version list per key (paged; hide-marker rows handled per T004).
- **Restore semantics from the T004 verdict:** restore = copy-into-place + explicit decision whether the newer version is kept or deleted (D5 point 4 — decide in-task per contract, surface to user).
- Permanent delete: capability-gated (`AppCapabilities.version_management`), confirm-heavy UX, shows storage-won estimate.
- All destructive ops name the exact thing being destroyed in human terms (§1).

## Done-conditions

- [ ] Version list/restore/permanent-delete verified against real bucket including re-listing truth
- [ ] Restore behavior matches the recorded D5 verdict exactly (contract-checked, not re-invented)
- [ ] Capability gate proven: disabled capability hides + backend refuses

## Landed

### Slice 1 — per-key version history, live walk + bridge surface (2026-12-06, `cd3c5bc`)

Code: `crates/app-core/src/versions.rs` (+ offline seam tests), `connection.rs` `list_file_versions` facade over b2-client's existing `b2_list_file_versions`, `crates/bridge/src/api/versions_surface.rs` + FRB regen (`listFileVersions` on the handle).

**Decisions + laws (test-pinned in `versions/tests.rs`):**

1. **LIVE walk per key — no versions cache** (slice-1 decision): version stacks change with every upload/copy/delete, so the T014 freshness/TTL machinery is deliberately not reused. A cached-versions treatment stays a design-pass question, not a slice-1 assumption.
2. **The group walk law**: b2 sorts rows by name, versions of one name contiguous (newest first). Walk with `prefix = <key>` + `start_file_name = <key>`; the walk starts AT the group and **the first row whose name differs ends it** — the prefix filter is NOT an exact-name filter (`photo.jpg.bak` follows `photo.jpg` and must never join its history). Sibling pages are never consumed; an absent-but-prefixed key yields an empty listing, not an error.
3. **Hide markers are DATA in version history**: a row `action:"hide"` is the name's current delete marker — it survives, flagged `delete_marker: true` (the browse view's hide filter does NOT apply here). Large-file `start` rows survive too; `action` stays verbatim (`upload`/`hide`/`start`) — the panel renders it, never guesses.
4. **Wire order preserved, never re-sorted** — newest-first within the group is remote truth the UI shows as-is.
5. **Honest truncation** reuses the T014 law (`MAX_WALK_PAGES` × `PAGE_SIZE = 50×1000`, `truncated: true` mid-group, never silently partial).
6. **Capability gate**: a build with `version_management` off gets a LOUD backend refusal, not an empty listing (T017 hide+refuse condition; destructive slices re-use the gate).
7. **Names law intact**: `key` verbatim (restore/delete truth), `display_name` mapped leaf, display-side only.
8. **Error taxonomy single-sourced**: the T014 `browse_error_to_bridge` mapper is now the one rebuild for both surfaces (Listing+status → B2, status-less → Transport/InvalidResponse, Db → Local).

Suites: app-core lib **139 passed** (`--skip keyring`; 133 + 6 new versions tests), bridge **16** (`--skip vault_status`), flutter analyze clean + **34**, clippy+fmt clean.

### Remaining (later slices)

- [ ] Slice 2 — restore: copy the old version back into place. Design note: rides T016's CopyMove, but the delete-target (when the user chooses to drop the newer version) is the PREVIOUS HEAD version id, not the copy source itself — CopyMove's delete leg deletes the source, so restore needs either a delete_source=false copy + explicit delete of the old head, or a CopyMove extension. Decide in-task per the recorded D5 verdict, surface the keep/drop choice in the UI.
- [ ] Slice 3 — permanent delete: all-versions fan-out (delete markers included), capability-gated, confirm-heavy UX with a storage-won estimate; destructive ops name the exact thing destroyed (§1).
- [ ] Real-bucket verification incl. re-listing truth (done-condition 1) — one live pass with captures if a law needs pinning.
- [ ] UI versions panel — waits for the user design pass (rows, delete-marker rendering, truncated banner).

