# T014 — Browse UI + cache/freshness rules + filename↔key mapping

- **Status:** `not-started`
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T012](T012-bridge-surface-app-shell.md), [T007](T007-client-auth-session-core-calls.md), [T006](T006-local-db-foundation.md) — listing calls + cache schema

## Goal

The file-manager core (plan §11/§9): browse buckets and folders with pagination, refresh, breadcrumbs, grid/list, multi-select — with honest cache semantics and the reversible key-mapping rules.

## Approach

- Listing: folders as key-prefixes (plan §6 truth), paged over `list_file_names` (large buckets must not freeze — §16 risk); hide markers filtered per T004 findings.
- **Cache freshness rules (defined, not improvised):** cached-folder view is default for instant feel, explicit refresh button + auto-refresh-on-stale (TTL), remote is never permanently authoritative (§12). Document the rules in the task file.
- **Mapping:** display names from `object_cache.original_key` with sanitization on download (Windows-illegal chars, NFC, collisions) — pure-function rules from T006 tested here end-to-end.
- Breadcrumbs, grid/list toggle, multi-select, keyboard nav minimums.

## Done-conditions

- [ ] Browse a bucket with >5k objects without UI freeze (pagination + cache)
- [ ] Refresh semantics behave per documented rules; stale cache never silently masks deletion
- [ ] Files with unicode/space/illegal-char keys display correctly and download with safe names (fixture-backed)

