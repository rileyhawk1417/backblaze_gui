# T020 — Quota / usage display

- **Status:** `not-started`
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T007](T007-client-auth-session-core-calls.md) — `b2_get_account_info` fields, [T014](T014-browse-ui-cache-rules.md)

## Goal

Family users see "how full is this" per connection (minor gap absorbed from review).

## Approach

- Account-level usage + caps from `get_account_info` (fields per T004 verification); per-bucket breakdown where the API gives it.
- Simple bar + numbers ("142 GB of 400 GB used") on the connection view; daily-cached with manual refresh (cheap call, don't hammer).
- Human units + rounding; no bytes-with-12-digits jargon (§1).

## Done-conditions

- [ ] Usage matches Backblaze's own dashboard within rounding on a live account
- [ ] Cached display + explicit refresh; no per-browse re-fetch
- [ ] Reads sensibly for a non-technical user review pass

