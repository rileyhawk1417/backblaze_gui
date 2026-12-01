# T007 — B2 client: auth/session + core object calls (fixture-mocked)

- **Status:** `not-started`
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md), [T004](T004-live-validation-campaign.md) — fixtures/contract gate the mock tests

## Goal

The `b2-client` crate: working auth/session state machine and the core call set, tested against the **locked fixtures** from T004 (routine CI = mocked only, per the testing strategy).

## Approach

- Calls (sized by the review-doc estimate of 12–18): `authorize_account`, token refresh loop on 401 (auto re-auth mandatory — D1), `create/list/delete_bucket` (capability-gated), `list_file_names` (+ versions), `upload_file` small path with upload-URL acquire/re-acquire, `download_file_by_name/id`, `hide_file`, `delete_file_version`, `copy_file`, `get_account_info`, `get_download_authorization`.
- Checksum policy (SHA1 vs CRC32c, per-part rules) as **verdicted by T004**, not by guesswork.
- Retry policy per API: 429/503 with `Retry-After`, bounded retries, no retries on auth errors (refresh instead).
- **Error taxonomy v0** (minor gap → task mapping): stable error codes as an enum + user-presentable messages defined in the core, not the UI.
- HTTP layer: `reqwest`; DTOs only across the crate boundary (D1 hygiene); no app types.
- Existing-crate mining: reuse gotchas (URL lifecycle, re-auth loop shape) noted from `backblaze-b2-client`, do not fork.

## Done-conditions

- [ ] All listed calls implemented and integration-tested against recorded fixtures (incl. token-expiry-mid-flow, 429, upload-URL re-acquire)
- [ ] Token refresh loop verified by fixture (401 → re-auth → replay original request)
- [ ] Error taxonomy v0 enum exists with stable codes
- [ ] `cargo tree` confirms the crate stays dependency-clean
- [ ] Upload URL / auth-token reuse policy settled (URLs live ~24h; cache across a batch vs re-acquire per-op) — carried from harness TODO note, 2026-11-29
- [ ] Upload-part receipt decoded as its OWN DTO (`fileId`/`partNumber`/`contentLength`/`contentSha1`) — harness aliased it to the upload-credentials struct (`UploadPart`), so part-echo fields are silently dropped by serde (2026-11-29 note)

