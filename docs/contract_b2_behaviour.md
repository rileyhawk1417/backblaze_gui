# B2 Behaviour Contract — empirical

**Status:** v0 draft (2026-11-29) — living doc; grows as T004 captures more paths.
**Authority ladder:** live capture (the arbiter) → pinned `b2sdk` source (behavior) → online prose docs (shape-at-a-glance). When these disagree, the fixture wins and this doc is edited to match.
**Fixture rule:** every fact below marked ✔ links a fixture in `crates/harness/fixtures/` (capture date inside it). Facts marked **TODO(t004)** are doc-sourced claims not yet verified live.

---

## Global wire conventions

| law | detail | evidence |
|---|---|---|
| Realm vs next-hop | `b2_authorize_account` is the ONLY call to the realm (`https://api.backblazeb2.com`). Every other call goes to `api_url` (`apiNNN.backblazeb2.com`) from the authorize response. | M1 live capture 2026-11-24 |
| Third-host law | All downloads (`b2_download_file_by_*`) go to `download_url` (`fNNN.backblazeb2.com`), never `api_url`. | fixture `download_file_by_id_headers_success` ✔ 2026-11-29 |
| Two-token law | Every upload/part URL response carries its OWN `authorizationToken` — for that URL only, distinct from the session token. | fixture `get_upload_url_success` ✔ 2026-11-29 |
| Wire casing | Requests and responses are camelCase (`#[serde(rename_all = "camelCase")]}`); **unknown fields are ignored by the server and must be ignored by our DTOs** (forward-compat). | all fixtures ✔ |
| Auth header | `Authorization: <token>`; realm call uses `Basic base64(keyId:key)`. | M1 live capture ✔ |
| Timestamps | All epoch timestamps are **ms** (`uploadTimestamp ≈ 1.79e12`) → `u64` in DTOs, never u32. | fixture `finish_large_file_success` ✔ |
| Units trap | B2 sizes are **decimal bytes** (GB = 1_000_000_000). Binary GiB literals in code are a standing trap: a 5 GiB part literal produced a >5GB 400 AND a <2-parts finish 400. | live capture 2026-11-26 ✔ |
| Doc panels lie | Sample-response panels in extracted docs can render `null` (unfilled templates), never the contract. B2 API docs are the *shape* reference only. | 2026-11-26 capture notes |

## Error envelope

Every B2 error body is `{"status": <int>, "code": "<snake_case>", "message": "<human>"}`.

| code seen | status | meaning | evidence |
|---|---|---|---|
| `bad_request` | 400 | semantic violation (e.g. `large files must have at least 2 parts`) | fixture `finish_large_file_fewer_than_2_parts.error` ✔ 2026-11-29 |
| `expired_auth_token` | 401 | token expired → **auto re-auth + replay is the planned M3 behavior** | doc-sourced. TODO(t004): capture live |
| Rate-limited family | 429 (503) | honor `Retry-After`; backoff law = M3 (T007/T008) | doc-sourced. TODO(t004): capture live |

Client-side contract: error parsing has NO lookahead — `b2_or_err` grabs the body text *before* consulting status, because `.json()`/`.text()` consume the response.

## Calls verified so far

### b2_authorize_account
- **GET** realm + `Basic` auth header, no body. (SDK's POST-empty also accepted — GET is our canonical.)
- v4 nests: `apiInfo.storageApi` — our DTOs read ONLY that subtree.
- Storage-api facts from M1 capture: `absoluteMinimumPartSize` 5_000_000 (fits u32 by construction); `recommendedPartSize` 100_000_000 (must be `u64`); `api_url`/`download_url`/`s3_api_url`. **Capability list drifts server-side**: 30 at M1 (2026-11-24) → 29 at T007 slice 1 (2026-11-29) — never pin a count; always count what the auth response carries.
- TODO(t004): capture full authorize fixture (currently only harness-printed facts, no file).

### b2_get_upload_url
- Request: `{ "bucketId": ... }` (JSON body, POST to `api_url`).
- Response: `{ bucketId, uploadUrl, authorizationToken }` — per-call credentials; uploadUrl binds bucket+auth. **Confirmed exactly these three fields live (2026-11-29)**: the fixture's `"fileId"` was a typed-echo artifact (see custody caveat in DTO laws), not wire data. Lifetime claimed ~24h (doc-sourced. TODO(t004): verify reuse across multiple uploads in one session).
- Fixture: `get_upload_url_success` ✔ 2026-11-29.

### b2_upload_file
- One POST to the `uploadUrl`. **Metadata travels in headers** (`X-Bz-File-Name`, `Content-Type` (e.g. `b2/x-auto`), `X-Bz-Content-Sha1` = hex computed by us), **body = raw bytes**.
- Default encryption: `SSE-B2` / `AES256` applied with zero request headers.
- Response = the `FileInfo` shape (see below). 7000-byte header limit (doc-sourced. TODO(t004)).
- Header-name law: forbidden/aliased headers (e.g. raw `Content-Disposition` vs `X-Bz-Info-…`) — TODO(t004): verify the full allowed set.
- **✔ live (2026-11-29):** `X-Bz-File-Name` is percent-encoded client-side (space + non-ASCII proven) and decoded server-side — names round-trip byte-exact through upload → get_file_info → list_file_names. Encoding is always-on (RFC 3986 unreserved set = alphanumeric + `-_.~`); over-encoding plain names is harmless because the server decodes.
- Error-policy note (b2-client): upload-auth-token failures are NOT the session-expired path — no re-auth replay on the third host; the retry answer is re-acquiring the upload URL (slice-3 policy).
- Fixture: `upload_file_success` ✔ 2026-11-29. SHA1 gate: computed == receipt == get_file_info == re-downloaded bytes (verified live 2026-11-29, all four lanes).

### b2_get_file_info
- Response = same `FileInfo` shape as the upload receipt → one DTO for both (consolidation law).
- Fixture: `get_file_info_success` ✔ 2026-11-29.

### b2_download_file_by_id
- GET `download_url/b2api/v4/b2_download_file_by_id?fileId=...`
- Metadata comes back in **`x-bz-*` response headers**; body is raw bytes. Contract lives in the headers — our DTO parses `fileId`, `fileName`, `contentType`, `contentSha1`, `uploadTimestamp`, `x-bz-info-*` map.
- **✔ live (2026-12-02, T007 slice-3 gate):** `x-bz-file-name` / `x-bz-info-*` values arrive in **URL-QUERY flavor encoding** — space→`+`, literal `+`→`%2B` (live-probed), `é`→`%C3%A9`, `&`→`%26`, `~` verbatim. Decode law: map `+`→`%20` then percent-decode — lossless (a literal `+` can never appear unencoded). Fixture: `download_headers_plus_encoding_success` ✔ 2026-12-02.
- Fixture: `download_file_by_id_headers_success` ✔ 2026-11-29 (bytes excluded by design).
- TODO(t004): `Range` header behavior; download-authorization-token path for private buckets (T019 territory).

### b2_get_download_authorization
- **✔ live (2026-12-02, T007 slice-3 gate):** response is EXACTLY `{authorizationToken, bucketId, fileNamePrefix}` — **no `expirationTimestamp` on live v4** (doc-scrape-era assumption removed; b2sdk's simulator sends one, the real API does not). Token allows downloads under the prefix WITHOUT the session token.
- Fixture: `get_download_authorization_success` ✔ 2026-12-02 (first RAW-value capture batch).

### b2_hide_file / b2_copy_file / b2_delete_file_version
- **✔ live (2026-12-02, T007 slice-3 gate):** hide receipt = `FileInfo` shape MINUS `fileRetention`/`legalHold`/`serverSideEncryption` (raw keys verified) → the trio is `Option` in b2-client `FileInfo`. Copy receipt DOES carry them (decodes as full FileInfo). Hide is NOT idempotent: hidden-then-hidden → 400 `already_hidden`.
- `b2_delete_file_version` removes ONE version (the `fileId` IS the version). Removing a NAME = delete every version incl. hide markers (current design for app deletes).
- Fixtures: `hide_file_success` ✔ 2026-12-02 (RAW-value capture batch).

### b2_create_bucket / b2_update_bucket (capability-gated in the app)
- **✔ live (2026-12-02, T007 slice-3 gate):** create → full bucket object; update same-type → 200 with `revision` bump; response keys match the client's 12-field `BucketInfo` model exactly (incl. `bucketInfo`, `corsRules`, `defaultServerSideEncryption`, `fileLockConfiguration`, `lifecycleRules`, `options`, `replicationConfiguration`).
- **Tier constraint (live):** `allPublic` flip → 401 `no_payment_history` — the account cannot make public buckets before payment. Family users on this tier physically cannot create public buckets (product-relevant safety note).
- `b2_list_buckets` with `bucketTypes: []` → `400 bad_request` (omit the key; the client's Option design is correct). Response = `{buckets: [...], nextBucketId}` — the array wrapper the harness type missed. TODO(t004): create-bucket duplicate-name error fixture.

### b2_upload_part (large files)
- `partSize` MUST come from `recommendedPartSize` (from auth), never literals. Part receipts: response echo includes `fileId`, `partNumber` (1-based), `contentLength`, `contentSha1`, `contentMd5` (Option) — **harness currently aliases this to the upload-credentials struct and drops the echo**; real DTO lands in T007 (tracked there).
- Last part may be small; every other part in `[absoluteMinimumPartSize, 5_000_000_000]` decimal.
- `b2_get_upload_part_url` returns its own token (two-token law) — verified live 2026-11-26.
- TODO(t004): 400-file-cursor/part-failure fixture (`part_sha1_mismatch`-style).

### b2_finish_large_file
- REQUIRES ≥2 parts (400 `bad_request` otherwise) — discovered live, NOT in extracted doc prose. Last part may be small (verified 1 byte-KB).
- Response = FULL upload-result `FileInfo` — not a summary. **Assembled large files report `contentSha1: "none"`** — the per-part SHA1 array is the verification path, not the assembled hash. `contentMd5` = real `null` → `Option<String>`.
- Fixtures: `finish_large_file_success` ✔, `finish_large_file_fewer_than_2_parts.error` ✔ 2026-11-29.
- TODO(t004): cancel_large_file fixture; start_large_file full shape (harness inferred = FileInfo family; confirm `partCount`/`partSha1Array` echo fields).

## FileInfo — the consolidated shape

One wire object family ⇒ one DTO (`crates/harness/src/types/files.rs`): upload receipt, get_file_info, finish_large_file, copy_file, hide_file.
- `legalHold`, `fileRetention` are NESTED `{isClientAuthorizedToRead, value}` — always sent on upload/get_file_info receipts. `Option` fields inside `value` decode to `None` silently if mis-typed (the silent-data-loss trap that motivated fixture tests).
- **✔ live (2026-11-29, T007 slice-2 gate):** nested shape confirmed against the real API with a required `bool` decode. Nuances the M2 typed-echo fixtures could NOT show: an authorized key (`master`) receives `fileRetention.value` as a **present-but-empty object** `{mode: null, retainUntilTimestamp: null}` — NOT null — while `legalHold.value` IS null. (b2sdk simulator's `_file_retention_dict` matches.) The harness `FileInfo` had `file_retention: FileRetentionValue` (flat) and silently swallowed the wrapper + inner object — fixed in harness + b2-client 2026-11-29.
- **✔ live (2026-11-29, T007 slice-2 gate):** `X-Bz-File-Name` percent-encoding — the client encodes the name (space + non-ASCII proven), the server decodes it; the name round-trips byte-exact through upload → `get_file_info` → `list_file_names`.
- **✔ live (2026-12-02, T007 slice-3 gate):** Download-side `x-bz-file-name` decodes in the **URL-QUERY flavor**: space→`+`, literal `+`→`%2B` (probed), so `+`→space mapping is lossless; decode = `+`→`%20` then percent-decode. Asymmetric-by-design with upload-side RFC 3986 always-encoding — both round-trip byte-exact now.
- **✔ live (2026-12-02, T007 slice-3 gate):** the **hide receipt omits `fileRetention`/`legalHold`/`serverSideEncryption` entirely** (raw keys: accountId, action, bucketId, contentLength, contentMd5, contentSha1, contentType, fileId, fileInfo, fileName, uploadTimestamp) while upload/get_file_info always carry them → the three fields are `Option` in b2-client `FileInfo`. Hide is NOT idempotent: double-hide → 400 `already_hidden`. Fixture: `hide_file_success.json` (first RAW-value fixture).
- `serverSideEncryption`: `{algorithm, mode}` always present.
- `contentSha1`: hex for small files, literal `"none"` for finished large files.
- `fileInfo` (custom metadata) = `BTreeMap<String, String>` — headers prefixed `X-Bz-Info-`.

## DTO/serde laws the fixtures taught us

1. Loud > silent: type mismatches that error at decode are *friends*; `Option` fields mis-typed decode to `None` and *lie* (fileRetention bug class). The `fileRetention` wrapper's `isClientAuthorizedToRead` is a REQUIRED `bool` for exactly this reason — a flat wire shape fails decode instead of lying.
2. One wire object ⇒ one type; aliases allowed for prose only; coincidental overlaps stay separate (see: `UploadPart` alias drift — TODO: real part-receipt DTO in T007).
3. `u64` for anything byte-ish or ms-epoch; `u32` only where the domain can't outgrow it (part counts, minimum parts).
4. Serialize derives on response DTOs too — fixtures and FFI both need it.
5. **Fixture custody caveat (learned 2026-11-29):** the current 6 fixtures are **typed echoes** — captured as `serde_json::to_value(decoded_struct)`, not raw bodies. They faithfully mirror what the struct could express and what the live decode DID accept, but they underreport raw wire fields the struct didn't model (e.g. the `get_upload_url` fixture's `"fileId": "(redacted)"` is a struct echo — the real v4 response is exactly `{bucketId, uploadUrl, authorizationToken}`). Future captures (T004 batch 3) must capture the RAW body Value; existing fixtures stay as-is (locked). Decode-shape tests (T028) therefore test what the struct accepts, while live gates arbitrate the wire.
