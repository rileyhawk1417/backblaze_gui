# T007 — B2 client: auth/session + core object calls (fixture-mocked)

- **Status:** `in-progress` — M3 builder mode (agent implements, user reviews per slice)
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md), [T004](T004-live-validation-campaign.md) — fixtures/contract gate the mock tests

## Slices (M3 builder mode — each lands green + live-verified before review)

- [x] **Slice 1 — scaffold + auth/session + auto-reauth (2026-11-29, landed):**
  - Deps: reqwest(json, async — no "blocking") + serde + thiserror 2 + tokio(sync only). `basic_auth` via reqwest — base64 dep dropped.
  - Error taxonomy v0 on `thiserror`: `B2{status,code,message}` + `Http(reqwest)`. **Trimmed on purpose**: harness's `MissingEnv`/`Io` were app-shell concerns; `InvalidResponse` returns when header-parsing calls exist (slice 2+). One variant only when something handles it.
  - `types/auth.rs` ported from harness: `AllowedPermissions`, `StorageApi`, `ApiInfo`, `AuthAccount`, + `KeyInfo`/`ListKeysResponse`/`ListKeysRequest`.
  - **Port catches (harness bugs fixed on arrival):**
    1. harness authorize did `.json().unwrap()` with no status check → a wrong key (401 body) would panic, not error. Fixed via `b2_or_err` (response-custody law: drain body first on error path).
    2. `applicationKeyExpirationTimestamp: Option<u32>` — u32 can't hold ms-epoch (~1.8e12), any expiring key would fail decode → `Option<u64>` (u64 wire law).
    3. `KeyInfo.expiration_time_stamp` renames to `expirationTimeStamp` (wrong wire name — would fail decode) → `expiration_timestamp`.
    4. `namePrefix` / `bucketIds` can be null on real keys → `Option` (b2sdk simulator is the wire source; doc scrape lost its tables).
  - `B2Session`: credentials + `RwLock<AuthAccount>` (session's only mutable state is refreshing itself; callers get snapshot clones, never hold locks across await). `post_json` helper: on 401 `expired_auth_token` → re-authorize once → replay identical request; second 401 propagates, never loops. 429/503+Retry-After deliberately NOT bundled — own slice 3 policy.
  - First real `post_json` caller: `b2_list_keys` (T007 call set; `get_account_info` struck from the list — v3-era call, no v4 doc page). DTO marked `TODO(t004)` for fixture capture (T028).
  - Gate: 3 unit tests green (authorize shape, u64 ms-epoch, list_keys nullables) · clippy 0 · fmt clean · **live run PASS** (authorize + list_keys against real account; part sizes match M1 values).
  - Note: capabilities count drifted 30 (M1, 2026-11-24) → 29 (2026-11-29) — server-side drift; contract doc gets a note.
- [x] **Slice 2 — core object calls part 1 (2026-11-29, landed):**
  - `types/files.rs`: `FileInfo` (consolidated, Deserialize+Serialize+Clone), `GetUploadUrlResponse` (clean 3-field shape — the harness `UploadPart` `Option<file_id>` echo verified as a typed-echo artifact, not wire data), `ListFileNamesResponse`, `ListFileVersionsResponse`, `FileRetention`/`FileRetentionValue`/`LegalHoldValue`/`ServerSideEncryptionValue`.
  - **fileRetention NESTED fixed in BOTH crates**: harness `FileInfo.file_retention: FileRetentionValue` was a silent-wrong decode — dropped `isClientAuthorizedToRead` and the inner value object (unknown-field tolerance). Ported as wrapper with REQUIRED `bool` so a flat wire shape fails loudly. `InvalidResponse` did NOT return in slice 2 — nothing parses headers yet (download header-parsing is slice 3); one-variant-when-handled law applied again.
  - `src/files.rs` methods: `get_upload_url` (post_json → auto-reauth applies), `upload_file` (third host + uploadAuthToken, deliberately NOT reauthed — error answer there is re-acquire, slice 3), `get_file_info`, `list_file_names`, `list_file_versions` (shared `ListFilesParams`; `delimiter` deferred — no caller yet). Takes file BYTES not paths — the client never touches the filesystem (scope law).
  - `X-Bz-File-Name` percent-encoding ALWAYS-ON (RFC 3986 unreserved set) — **live-proven round-trip**: name with space + `é` came back byte-exact through upload → get_file_info → list_file_names.
  - New deps: `sha1 0.11` (`X-Bz-Content-Sha1` is a wire contract), `hex 0.4`, `percent-encoding 2.3`.
  - Gate: **10 unit tests green · clippy 0 · fmt clean · LIVE PASS** — upload `t007 slice2 smoke é <ms>.txt` (56 B), SHA1 matched local == receipt == get_file_info; `fileRetention` decoded `{authorized: true, value: Some({mode: None, …})}` — **value is a present-but-empty object, NOT null** (nuance no fixture could show); `legalHold.value` null. Contract doc updated (nested ✔, encoding ✔, upload_url exact shape ✔, capability-drift 30→29 note).
  - **Fixture custody caveat recorded**: the 6 M2 fixtures are typed echoes (re-serialized decoded structs), not raw bodies — batch-3 captures must go raw; existing fixtures stay locked. README amended.
  - Leftover: one smoke file remains in the bucket — slice 3's first `delete_file_version` gate deletes it.
  - **GATE REVIEWED (user, 2026-11-29): pass.** Feedback: feels like repetition over the harness — acknowledged; remaining port surface is small (delete/hide/copy/download), bucket CRUD proposed for MVP cut (pending user approval).
- [ ] **Slice 3 — core object calls part 2 + policies:** `delete_file_version`, `hide_file`, `copy_file`, `get_download_authorization`, bucket calls (capability-gated), 429/503 + `Retry-After` retry policy, upload-URL/token reuse decision.
- [ ] **Slice 4 — large-file set + receipt DTO:** `start_large_file` / `upload_part` / `finish_large_file` / `cancel_large_file` / `list_parts` / `list_unfinished_large_files`; upload-part receipt as **its own DTO** (harness alias drift silently dropped the echo — 2026-11-29 note); checksum policy as verdicted by T004.
- [ ] **Slice 5 — fixture-mocked tests (with T028):** decode fixtures through `B2Session::from_auth` seam; token-expiry-mid-flow + upload-URL re-acquire scenarios.

## Goal

The `b2-client` crate: working auth/session state machine and the core call set, tested against the **locked fixtures** from T004 (routine CI = mocked only, per the testing strategy).

## Approach

- Calls (sized by the review-doc estimate of 12–18): `authorize_account`, token refresh loop on 401 (auto re-auth mandatory — D1), `create/list/delete_bucket` (capability-gated), `list_file_names` (+ versions), `upload_file` small path with upload-URL acquire/re-acquire, `download_file_by_name/id`, `hide_file`, `delete_file_version`, `copy_file`, `get_download_authorization`. (`get_account_info` struck 2026-11-29 — v3-era call, no v4 doc page.) Also landed slice 1: `b2_list_keys`.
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

