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
- [x] **Slice 3 — core object calls part 2 + policies (LANDED 2026-12-02, live gate PASS):**
  - Methods: `delete_file_version` (one version per call — removing a NAME = delete every version incl. hide markers), `hide_file`, `copy_file`, `get_download_authorization`, `download_file_by_id` (header-parsing), bucket set `create/list/update/delete` (full code kept; exposure is an `AppCapabilities` gate).
  - Retry policy: 429/503 in `post_json` — bounded 3 attempts, honor `Retry-After` clamped `[1,30]`, else 1/2/4s exponential; 401 `expired_auth_token` replay-once stays on the non-timer path. `B2Error::B2` grew `retry_after: Option<u64>` (read from headers BEFORE the body is drained — response-custody law). `InvalidResponse` variant returned — download header parsing is its first handler.
  - **LIVE GATE surface (each fact now coded + fixture-banked, batch-3 RAW custody):**
    1. **Hide receipt omits retention/hold/SSE** — raw keys exactly `{accountId, action, bucketId, contentLength, contentMd5, contentSha1, contentType, fileId, fileInfo, fileName, uploadTimestamp}` → `FileInfo.file_retention/legal_hold/server_side_encryption` went `Option` (upload/get_file_info still decode populated values). `already_hidden` on double-hide (400, not idempotent).
    2. **`b2_get_download_authorization` = EXACTLY 3 fields** `{authorizationToken, bucketId, fileNamePrefix}` — no `expirationTimestamp` on live v4 (doc-scrape assumption removed; b2sdk sim sends one).
    3. **Download `x-bz-file-name` = URL-QUERY flavor encoding**: space→`+`, literal `+`→`%2B` (live-probed `t007 plus+probe <ms> é&~.txt`), `é`→`%C3%A9`, `&`→`%26`, `~` verbatim. Lossless decode law: map `+`→`%20` then percent-decode. Name round-trip now proven byte-exact on the download path too.
    4. Bonus findings: `update_bucket` same-type → 200 with revision bump (response keys = the full BucketInfo 12-field model); **allPublic flip rejected `401 no_payment_history`** — account tier literally cannot create public buckets (product-relevant safety note for family users); `bucketTypes: []` in `b2_list_buckets` → `400 bad_request` (omit the key instead — client's Option design already correct).
  - Smoke: `examples/slice3_smoke.rs` — upload→copy→download (sha1 + name round-trip)→hide→3×delete→0 leftovers→scratch bucket create/update/delete; self-cleans every run. 17 tests green · clippy 0 · fmt clean · live PASS (twice, consecutive runs) · zero identifiers committed.
  - **GATE REVIEWED (user, 2026-12-02): pass, no complaints.** Bucket CRUD stays as code (capability-gated); MVP scope cut never formalized — no pruning needed.
- [x] **Slice 4 (LANDED 2026-12-02) — large-file set + receipt DTO, live-verified:**
  - `types/large_file.rs` — `UploadPartReceipt` as **its OWN DTO** (8 raw keys `{b2Checksum, contentLength, contentMd5, contentSha1, fileId, partNumber, serverSideEncryption, uploadTimestamp}` — the alias-drift hole is CLOSED); `GetUploadPartUrlResponse` (3 fields, separate from `GetUploadUrlResponse`); `CancelLargeFileResponse` (exactly 4 fields — no uploadTimestamp/action); `ListUnfinishedLargeFilesResponse` carrying **both** `nextFileId` AND `nextFileName` (harness dropped the name key); `ListPartsResponse`; `ListUnfinishedFilesParams` (pub, Default, flatten-verified by unit test); finish = full `FileInfo` (raw `finish_large_file_full_file_info.json` variant capture).
  - `large_files.rs` — 7 methods: `start_large_file`, `get_upload_part_url`, `upload_part` (third-host law: no re-auth, no rate retry — same policy as `upload_file`), `list_parts`, `finish_large_file`, `cancel_large_file`, `list_unfinished_large_files`. Split law invoked: files.rs sat at 8 methods → this family gets its own module.
  - **Live facts (RAW-probed 2026-12-02):** uploadPartUrl is REUSABLE across parts (both parts through ONE URL, partNumber 1+2, 200s); part `contentMd5` = real base64 value; `b2Checksum` = null on SHA1-only path (v4-checksum-era field); part SSE present; start receipt = full FileInfo family; finish `contentSha1`="none" + **assembled end-to-end verify sha1(p1+p2)==downloaded (5,001,024 bytes)**; unfinished listing carries BOTH next keys; cancel receipt = 4 fields. Request-side naming asymmetry: unfinished listings take `namePrefix`, `b2_list_file_names` takes `prefix` (crossed → 400 unknown-field, probed).
  - Smoke: `examples/slice4_smoke.rs` — self-cleaning (leftover cancel+delete) two-part finished flow + cancel flow; asserts URL reuse, part sha1s, list_parts sizes, assembled download sha1, listing 1→0 across cancel. 24 tests green · clippy 0 · fmt clean · live PASS (+ a second full curl-probe pass) · zero leftovers (finished + unfinished sweep both verified 0) · zero identifiers committed.
  - Fixtures: batch-4 RAW captures (7 files, banked under the atomic capture+bank discipline) — README amended (uploadUrl-embeds-fileId redaction fact + prefix/namePrefix asymmetry).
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

