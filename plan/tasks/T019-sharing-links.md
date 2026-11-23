# T019 — Sharing links

- **Status:** `not-started`
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T007](T007-client-auth-session-core-calls.md) — download authorization tokens, [T014](T014-browse-ui-cache-rules.md)

## Goal

Create/copy/manage share links for private-bucket files without users understanding authorization (plan §9, §1).

## Approach

- `b2_get_download_authorization` token + friendly URL builder; expiry choices in human time ("1 hour / 1 day / 1 week / custom").
- Copy-link UX + list-of-created-links per connection (with expiry visibility); delete = revoke server-side where semantics allow (record what B2 actually allows — token expiry vs revocation, per T004 findings).
- Bucket-public caveat surfaced when applicable (public buckets: plain URL, warn appropriately).

## Done-conditions

- [ ] Share link works from a private bucket for an unauthenticated recipient (browser test)
- [ ] Expiry behavior matches reality (expired link fails after the chosen window)
- [ ] Manage-links view accurate about revocation reality (no fake "revoke now" if B2 can't)

