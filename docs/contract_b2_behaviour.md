# B2 Behaviour Contract — empirical

**Status:** v0 draft (2026-11-29) — living doc; grows as T004 captures more paths.
**Authority ladder:** live capture (the arbiter) → pinned `b2sdk` source (behavior) → online prose docs (shape-at-a-glance). When these disagree, the fixture wins and this doc is edited to match.
**Fixture rule:** every fact below marked ✔ links a fixture in `crates/harness/fixtures/` (capture date inside it). Facts marked **TODO(t004)** are doc-sourced claims not yet verified live — T004 folded 2026-12-04; each remaining item is routed to the slice that consumes it (fold map in the task file), and capture-once stays the law for anything a new slice needs live-evidenced.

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

- **✔ live (2026-12-08, Tier-B leg):** **Content-Length is MANDATORY on every upload — even a zero-byte file.** An empty-body POST without the header gets `411 length_required` on the wire; reqwest derives the header from a non-empty body but silently OMITS it for an empty one, so the client sets `Content-Length: <len>` explicitly (part uploads in `large_files.rs` already did). Zero-byte files are legal uploads with `Content-Length: 0`.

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
- **✔ live (2026-12-06, T016 D5 gate, RAW):** rename/move ground truth closed:
  - `b2_copy_file` receipt (`copy_file_success.json`): request is `{sourceFileId, fileName}` only; receipt echoes the **DESTINATION name byte-exact incl. unicode through the JSON body** (the header-encoding law is upload-side only). Receipt `action` = **"copy"**, `contentSha1` = REAL sha1 of the copied bytes (not "none" — parts-assembled sources still carry "none" per that law), full FileInfo family incl. retention/legalHold/SSE. v4 `metadataDirective` default = copy source metadata (`fileInfo` map follows the source).
  - **Overwrite = version accumulation** (`copy_file_same_name_second_version.json`): copying into an existing name is 200 + a NEW version — no 400, no replacement, old versions intact. Wire ground truth for the move/copy confirm dialog (D5 policy: surface, don't hide).
  - **Listing quirk:** in `b2_list_file_versions` rows, copies show `action: "upload"` (`copy_file_accumulation_versions_list.json`) while the copy RECEIPT says `"copy"` — the app's version-name/delete walk keys on names + rows, never on receipt-vs-row action parity. (Rows: destination name twice + source once, all `upload`.)
  - Bad source id → `400 bad_request`, message `Bad file ID: <id echo>` (`copy_file_bad_source.json` — bucket id scrubbed from the echoed id per redaction law). A move that already deleted its source versions races to this error per remaining child.
  - `b2_delete_file_version` receipt = `{fileId, fileName}` only (`delete_file_version_success.json`).
  - **Move = copy(source) + delete(source version):** data-loss direction is always toward MORE copies — an interrupted move leaves the copy intact and the delete un-run (fan-out per T015 batches; no fake-atomicity).
- **b2_copy_part (T016 slice 2, doc-sourced 2026-12-06 v4 — no live capture yet):** request `{sourceFileId, largeFileId, partNumber, range?}` — the destination field is `largeFileId` (a started large file), NOT `destinationFileId`; `range` is the INCLUSIVE header form `bytes=<start>-<end>` (engine sends `offset + len - 1`, pinned at the serde boundary; `None` = whole file). The response re-uses the `UploadPartReceipt` shape (`{fileId, partNumber, contentLength, contentSha1, ...}`). No numeric part-size cap is documented (partNumber ≤ 10000 is the only wired limit); errors in scope: `400 source_too_large`, `416 range_not_satisfiable`; copied parts inherit the destination's content type/encryption (fixed by `b2_start_large_file`). Engine law riding on this: every slice ≤ the 5 GB DECIMAL single-call ceiling (recommended part size clamped to the ceiling before planning), receipts verified for order/duplicates/finish-total only — digests are server echoes for bytes the engine never held. **TODO(t016-live): capture-once on the overnight wired run (synthetic ~5.2 GB upload → copy → kill/resume proof).**

### b2_create_bucket / b2_update_bucket (capability-gated in the app)
- **✔ live (2026-12-02, T007 slice-3 gate):** create → full bucket object; update same-type → 200 with `revision` bump; response keys match the client's 12-field `BucketInfo` model exactly (incl. `bucketInfo`, `corsRules`, `defaultServerSideEncryption`, `fileLockConfiguration`, `lifecycleRules`, `options`, `replicationConfiguration`).
- **Tier constraint (live):** `allPublic` flip → 401 `no_payment_history` — the account cannot make public buckets before payment. Family users on this tier physically cannot create public buckets (product-relevant safety note).
- `b2_list_buckets` with `bucketTypes: []` → `400 bad_request` (omit the key; the client's Option design is correct). Response = `{buckets: [...], nextBucketId}` — the array wrapper the harness type missed. TODO(t004): create-bucket duplicate-name error fixture.
- **T028 slice 1 (lifecycle rules, doc-sourced 2026-12-08 + typed client surface):** `b2_update_bucket` accepts `lifecycleRules: [ {fileNamePrefix, daysFromUploadingToHiding, daysFromHidingToDeleting, ...} ]`; on the wire ABSENT = leave rules unchanged, PRESENT `[]` = clear them all (the client's serde skip carries exactly this distinction; we never send a null array element). `b2_get_bucket` reads the identical 12-field bucket shape back — this is how the recycle-bin feature OBSERVES rules managed elsewhere (web console). **Timing is approximate:** B2 evaluates lifecycle rules periodically (can lag ~a day); any UI deadline renders "≈", never guaranteed. **Object-Lock exemption:** files under an active file-lock retention (`fileLockConfiguration`) are exempt from lifecycle purge — a trash copy on a locked bucket can outlive its "≈" deadline; the UI must say so, and the recycle-bin deadline copy only promises deletion of PURGABLE copies. TODO(t028-live): capture-once round-trip fixture via `examples/lifecycle_roundtrip.rs` (set → get → clear → get → delete). **DONE live 2026-12-08, with a wire finding:** `b2_get_bucket` is RETIRED — 404 `not_found` on every route with a valid id, docs page gone; one-bucket reads ride `b2_list_buckets` with the `bucketId` filter (same 12-field shape, rule read back verbatim). Fixture pass: scratch bucket up → trash rule `{fileNamePrefix:"trash/", daysFromUploadingToHiding:1, daysFromHidingToDeleting:7}` set → read back verbatim → cleared via present-`[]` → read back 0 rules → bucket deleted.
- **T028 restore-trust (live capture 2026-12-08, `examples/trash_restore_live.rs`):** `b2_copy_file` FROM a HIDDEN source version (by fileId) lands a fresh visible `upload` version with the exact source sha — restoring onto a key whose newest version is a hide marker RESURRECTS it with the marker preserved beneath (version history intact); **restore needs NO un-hide**. This is the trust fact for trash copies that have auto-hidden (day 1 → purge window): a pure copy still restores. **Cap interaction (same capture):** with the account's daily download/Class-B cap exhausted, `b2_copy_file` 403s `download_cap_exceeded` — restore (and trash-move copy) fail LOUD under a cap window and retry after reset; listings/read API remain readable. Wire minimum capture pending (see timing arm below): the rule set either accepts `daysFromUploadingToHiding: 0` (immediate-hide) or B2 rejects with a minimum — `examples/trash_timing_live.rs arm` prints the verdict, then `check` (read-only) reports stages fresh `[{action:upload}]` / hidden `[{action:hide},{action:upload}]` / purged `[]` with UTC ages; purge = the contract's `≈` confirmation. **Timing capture CUT 2026-12-09:** the instrument (waiter + scheduled observer + fixture) was audit-cut before any flip was seen — the account's cap window stayed closed all of 2026-12-08/09, the probe object itself went 404 (fixture drift), and the waiter died systemically at every relaunch. Timing values therefore remain the doc-sourced approximations stated above (hide ≈1 d, purge ≈1 d later; `daysFromUploadingToHiding: 0` minimum verdict UNVERIFIED — a rejection surfaces loud through the rule-set error paths).
- **T028 slice 3 (composite trash verbs, doc-sourced 2026-12-08):** the recycle-bin delete rides ONE engine job — `b2_copy_file` the head content to `trash/<key>` (one-call, ≤ 5 GB ceiling — > 5 GB refuses loud; no sliced trash composite yet), then `b2_delete_file_version` over the ORIGINAL's whole frozen stack (versions + hide markers, enqueue-time walk). Wire-order laws: the copy receipt GATES every delete (a crash before the copy never deletes the original; a crash mid-stack leaves the parked trash copy standing — data-loss drifts toward MORE copies); the enqueue walk refuses truncated/empty/headless loud. **Restore is a PURE `b2_copy_file`** from the pinned trash version back under the original name (version accumulation adds a copy; the trash version STAYS for its purge timer) — restore takes the trash version's own file id (a trash key can hold several copies; UI restores by id). Lifecycle purge timing ("≈ N days") applies per slice-1 above; hide markers inside `trash/` are rows, and empty-trash = one permanent-delete composite job per trashed key, refused when the trash listing is truncated.

### b2_start_large_file
- **✔ live (2026-12-02, T007 slice-4 gate):** response is the FULL FileInfo family (14 keys incl `fileRetention`/`legalHold`/`serverSideEncryption`); `fileInfo` echo round-trips the request map as a normal FileInfo object. Fixture: `start_large_file_success.json` (RAW).

### b2_upload_part (large files)
- `partSize` MUST come from `recommendedPartSize` (from auth), never literals. Last part may be small; every other part in `[absoluteMinimumPartSize, 5_000_000_000]` decimal.
- `b2_get_upload_part_url` returns its own token (two-token law) — verified live 2026-11-26. **✔ live (2026-12-02):** v4 response is EXACTLY `{fileId, uploadUrl, authorizationToken}` — 3 fields, and **the `uploadPartUrl` is REUSABLE across parts of the same file** (both probe parts went through one URL; partNumber 1 then 2, 200s each). One part-url acquisition per file is the v0 pattern; per-part re-acquisition is the transfer engine's (T010) policy space.
- **✔ live (2026-12-02, T007 slice-4 gate, RAW):** part receipt = 8 keys `{b2Checksum, contentLength, contentMd5, contentSha1, fileId, partNumber, serverSideEncryption, uploadTimestamp}` — its OWN DTO (`UploadPartReceipt`), killing the harness alias-drift. `contentMd5` is a REAL base64 value on live v4 (kept Option — nullable family-wide); **`b2Checksum` is null on the SHA1-only path** (v4-checksum-era field, populated when CRC32c policies land); SSE present. `list_parts` items = the same 8-key receipt (one wire object ⇒ one type); listing = `{nextPartNumber, parts: [...]}`. Fixtures: `upload_part_success.json`, `list_parts_success.json`, `get_upload_part_url_success.json` (all RAW).
- Request-side asymmetry (v4): `b2_list_unfinished_large_files` takes **`namePrefix`** while `b2_list_file_names` takes **`prefix`** — crossed names → 400 `unknown field` (probed 2026-12-02).
- **✔ live (2026-12-02, T008 slice-2 gate, RAW):** checksum-mismatch error-path CLOSED: wrong `X-Bz-Content-Sha1` on a part → `400 bad_request`, message `Checksum did not match data received` (NOT a b2-specific code). The part is NOT stored — `list_parts` right after shows only the clean parts, and the same `partNumber` retried immediately with the correct digest succeeds. A full `recommendedPartSize` (100,000,000-byte) part uploads fine on this tier; the 5,000,000-byte remainder part follows. Fixture: `upload_part_checksum_mismatch.error.json` + `upload_part_100mb_success.json` (batch 5).

### b2_finish_large_file
- REQUIRES ≥2 parts (400 `bad_request` otherwise) — discovered live, NOT in extracted doc prose. Last part may be small (verified 1 byte-KB).
- Response = FULL upload-result `FileInfo` — not a summary. **Assembled large files report `contentSha1: "none"`** — the per-part SHA1 array is the verification path, not the assembled hash. `contentMd5` = real `null` → `Option<String>`.
- **✔ live (2026-12-02, T007 slice-4 gate):** end-to-end verification executed — `sha1(part1+part2)` == SHA1 of the assembled downloaded bytes (5,001,024). The "none" receipt means the client owns assembled-hash verification (T008/T010 concern). Fixture: `finish_large_file_full_file_info.json` (RAW variant; the locked `finish_large_file_success.json` typed echo stays).
- **✔ live (2026-12-02, T008 slice-2 gate, RAW):** the >100MB done-condition: 105,000,000 bytes across parts 100,000,000 + 5,000,000 — `contentLength 105000000`, `contentSha1 "none"`, NO parts array on the response, and end-to-end `sha1(download) == sha1(local source)` on tmpfs-deterministic random bytes. Receipt shape is size-independent (same 14 keys as the 5MB variant). Fixture: `finish_large_file_105mb_success.json`.
- **✔ live (2026-12-04, T011 slice-3 kill-test):** the `"none"` law rides DOWNLOADS of parts-assembled files too — `b2_download_file_by_id` transports `contentSha1 "none"`, so small-file download integrity (engine: received-hash AND transport-reported both vs expected) can never pass on one; the CLIENT owns assembled-hash verification — the kill-test harness proves a resumed multipart byte-exact by hashing the session-side download against the source.

### b2_cancel_large_file / b2_list_unfinished_large_files
- **✔ live (2026-12-02, T007 slice-4 gate, RAW):** cancel receipt is EXACTLY 4 fields `{accountId, bucketId, fileId, fileName}` — no `uploadTimestamp`, no `action`. Fixture: `cancel_large_file_success.json`.
- **✔ live (2026-12-02, T008 slice-2 gate):** request-side: `b2_cancel_large_file` takes **`fileId` only** in v4 — adding `fileName` → 400 `unknown field in CancelLargeFileRequest` (asymmetric with `b2_delete_file_version`, which needs both).
- **✔ live:** unfinished listing = `{files: [FileInfo...], nextFileId, nextFileName}` — **BOTH pagination keys arrive** (the harness type carried only `nextFileId` and silently dropped the name key). Fixture: `list_unfinished_large_files_success.json` (RAW).
- **✔ typed + mocked (2026-12-04, T011 slice-2):** the `list_unfinished_large_files` walk lives in `B2Session::list_unfinished_files_all(bucket_id)` (`large_files.rs`) — request v4 carries `bucketId` only (no `startFileId`/`namePrefix` on the first page; later pages send CONTINUATION fields), and the walk advances with WHICHEVER continuation key arrives: `nextFileId` OR `nextFileName` (B2 may emit one, the other, or both at the page end); the walk stops only when both keys decode as `null`. Loop cap 100 pages → `B2Error::InvalidResponse { what: "...pagination exceeded the 10,000 unfinished-file bucket cap" }` (b2 caps a bucket at 10,000 unfinished large files). Mock probes: `list_unfinished_files_all_walks_both_pagination_keys` (2-page walk, both keys verbatim round-tripped) + `list_unfinished_fixture_decodes_both_pagination_keys` (RAW fixture → typed response).
- TODO(t004) from the finish section is CLOSED by this block: cancel + start fixtures captured; `start_large_file` = confirmed full FileInfo family (no `partCount`/`partSha1Array` echo on live v4 receipts).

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
2. One wire object ⇒ one type; aliases allowed for prose only; coincidental overlaps stay separate (the `UploadPart` alias drift is CLOSED 2026-12-02: `UploadPartReceipt` is its own DTO, and the credentials DTOs (`GetUploadUrlResponse`/`GetUploadPartUrlResponse`) are separate 3-field structs).
3. `u64` for anything byte-ish or ms-epoch; `u32` only where the domain can't outgrow it (part counts, minimum parts).
4. Serialize derives on response DTOs too — fixtures and FFI both need it.
5. **Fixture custody caveat (learned 2026-11-29):** the current 6 fixtures are **typed echoes** — captured as `serde_json::to_value(decoded_struct)`, not raw bodies. They faithfully mirror what the struct could express and what the live decode DID accept, but they underreport raw wire fields the struct didn't model (e.g. the `get_upload_url` fixture's `"fileId": "(redacted)"` is a struct echo — the real v4 response is exactly `{bucketId, uploadUrl, authorizationToken}`). Future captures (T004 batch 3) must capture the RAW body Value; existing fixtures stay as-is (locked). Decode-shape tests (T028) therefore test what the struct accepts, while live gates arbitrate the wire.
   **✔ test-enforced (2026-12-02, T007 slice-5):** the typed-echo `fileRetention` flat shape now decode-FAILS loudly in the b2-client fixture suite (`tests/fixtures_decode.rs` pins the required-bool rejection), with the RAW wire form from the batch-4 start capture decoding cleanly. Fixture files untouched; the assertion proves the custodied echo can never silently decode again.
6. **Upload-URL acquire policy (settled 2026-12-02, T007 done-condition):** v0 thin client = **acquire-per-op** — `b2_get_upload_url` before every `upload_file`; the session never caches upload credentials. Live slice-4 evidence (one part URL serving both parts of a file) shows caching is VIABLE, so caching per-batch remains open policy space for the T010 transfer engine — the thin client deliberately does not decide it. A per-op failure of the UPLOAD token is not the session-expired path (no re-auth; re-acquire the URL).
