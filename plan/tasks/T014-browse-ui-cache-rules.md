# T014 — Browse UI + cache/freshness rules + filename↔key mapping

- **Status:** `in-progress` — slice 1 (**data layer, shell-only**) landed; the visual page waits for the user design pass
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T012](T012-bridge-surface-app-shell.md), [T007](T007-client-auth-session-core-calls.md), [T006](T006-local-db-foundation.md) — listing calls + cache schema

## Goal

The file-manager core (plan §11/§9): browse buckets and folders with pagination, refresh, breadcrumbs, grid/list, multi-select — with honest cache semantics and the reversible key-mapping rules.

## Approach

- Listing: folders as key-prefixes (plan §6 truth), paged over `list_file_names` (large buckets must not freeze — §16 risk); hide markers filtered per T004 findings.
- **Cache freshness rules (defined, not improvised):** cached-folder view is default for instant feel, explicit refresh button + auto-refresh-on-stale (TTL), remote is never permanently authoritative (§12). Document the rules in the task file.
- **Mapping:** display names from `object_cache.original_key` with sanitization on download (Windows-illegal chars, NFC, collisions) — pure-function rules from T006 tested here end-to-end.
- Breadcrumbs, grid/list toggle, multi-select, keyboard nav minimums.

## Freshness rules (the documented contract — slice 1 landed them as code + law)

Landed in `crates/app-core/src/browse.rs` + `db` helpers; the seams are offline-tested (fake fetch closures over an in-memory DB, 11 tests).

1. **Cache-serve window (TTL).** A folder view serves `object_cache` rows under
   the view prefix when `bucket_cache.last_listed` is younger than
   **`LISTING_TTL = 60 s`** (the locked default; vetoable at the design pass —
   one constant, `app-core/src/browse.rs`). `from_cache: true` on such views.
2. **Auto-refresh-on-stale.** Once the stamp exceeds the TTL, the NEXT folder
   view does NOT silently serve the stale cache: it walks the remote prefix
   (`b2_list_file_names`, `maxFileCount = PAGE_SIZE = 1000`, continuation until
   exhausted) and replaces the cache — **stale-cache-never-masks-deletions** is
   structural, not a promise: the walk's delete-then-insert under the walked
   prefix drops every remotely-removed key (`replace_objects_under_prefix`, one
   transaction). Prefix-scoped refreshes never touch other prefixes' rows.
3. **Explicit refresh.** `force_refresh: true` walks regardless of freshness.
4. **Honest truncation.** A walk caps at `MAX_WALK_PAGES = 50` × 1000 = 50 000
   keys; `truncated: true` means the view is a visible PREFIX of the real
   listing — the UI must surface it, never pass it off as completeness.
5. **Hide-marker law (T004 finding).** `b2_list_file_names` returns one entry
   per name; a soft-hidden name arrives with `action: "hide"` — filtered at the
   data layer: never cached, never displayed, from any view.
6. **Folder model (§6).** Folders are key-prefixes: a view of `prefix` splits
   cached keys into child folders (segment before the first `/` past the
   prefix, trailing `/` kept) and leaf files. UI prefixes must sit on a `/`
   boundary (`""` = root, `"docs/"`).
7. **Mapping law (T006, now surfaced).** Storage keeps `original_key` verbatim;
   the view carries BOTH `key` (transfer truth) and `display_name`
   (NFC + Windows-illegal-char sanitize, `crate::db::display_name_of`), and the
   display name never feeds back into stored keys.
8. **Numbers law.** `content_length` / `upload_timestamp` cross as `u64` → Dart
   `BigInt` (wire law, no u32 truncation).

## Slice 1 (data layer, shell-only) — landed surface

- `app-core/src/browse.rs` — `list_folder` (serve-or-walk seam, generic fetch
  closure → offline-testable), `FolderListing`/`FileEntry`, `WalkPage`,
  `BrowseError` (Db / structured Listing), TTL/PAGE_SIZE/MAX_WALK_PAGES consts,
  stamp-age parser (UTC, clock skew = maximally fresh).
- `app-core/src/db/mod.rs` — `list_objects_under_prefix` +
  `replace_objects_under_prefix` (verbatim-key LIKE with `ESCAPE '\'` —
  `%`/`_`/`\` in keys never become SQL patterns; delete+insert+stamp one tx).
- `bridge/src/api/browse_surface.rs` — `ConnectionHandle::list_folder` +
  `FolderListingDto`/`FileEntryDto`; taxonomy-preserving error mapping
  (Listing+status → `B2`, status-less → `Transport`/`InvalidResponse`), then
  FRB codegen (`listFolder` on the handle, `u64` → `BigInt`).
- **No UI ships in this slice.** The >5k no-freeze condition's data half is
  proven here (one indexed range scan per view, however large the bucket); the
  UI-condition check rides the design pass.

## Done-conditions

- [ ] Browse a bucket with >5k objects without UI freeze (pagination + cache) — data layer landed; UI pending design pass
- [ ] Refresh semantics behave per documented rules; stale cache never silently masks deletion — data layer landed (rules 1–4 above, tested)
- [ ] Files with unicode/space/illegal-char keys display correctly and download with safe names (fixture-backed) — display-side law landed in slice 1; download-leg fixture capture rides T016 D5

