# Fixtures — capture law

Locked captures from live B2 runs. Part of the D1 capture-once strategy
(`plan/tasks/T004-live-validation-campaign.md`). Rule: modification only by
deliberate re-capture with a stated reason. Every fixture records when it was
captured — `captured_at` (ISO, curl captures) or `captured_at_unix_ms`
(harness captures).

## Redaction law (repo is going public — enforced at capture time)

Credentials AND identifiers never pass through a fixture verbatim:

| kind        | keys                                             | placeholder   |
| ---         | ---                                              | ---           |
| credentials | `authorizationToken`, `uploadAuthToken`          | `"(redacted)"` |
| identifiers | `accountId`, `bucketId`, `fileId`                | `"(redacted)"` |
| locations   | `uploadUrl`, `downloadUrl`                       | `"(redacted)"` |

**`fileId` embeds the bucket id** (`4_z<bucketId>_...`) — redact the whole
value, never substring-scrub it. Bucket NAME is an identifier too; wrap keys
that name the bucket (`bucket`/`bucketName`) use `"(redacted)"`.

Kept verbatim (they carry the contract): SHA1s, sizes, timestamps, error
bodies, note fields, names of synthetic test files.

## Mechanics

- **Harness captures** (`src/main.rs`): `capture_fixture()` wraps the response
  in an envelope and redacts recursively using `REDACT_KEYS`. Extend that list
  when a new bearer/identifier field appears.
- **Curl captures**: hand-redact with the same table. JSON edits go through a
  parser (`python3 json` round-trip), never regex.
- **Naming**: `<call>_<variant>.json` — e.g. `get_upload_url_success.json`,
  `finish_large_file_fewer_than_2_parts.error.json`.
