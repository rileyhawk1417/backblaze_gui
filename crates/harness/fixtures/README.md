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
- **Custody law (2026-11-29 amendment):** the first 6 fixtures (all 2026-11-29) are **typed**
  echoes — `serde_json::to_value(decoded_struct)`, not raw bodies. They mirror
  what the struct accepts, but silently drop any raw wire field the struct
  didn't model. **Batch 3 (2026-12-02, T007 slice-3 gate) holds the first
  RAW-value captures:** `hide_file_success.json`,
  `get_download_authorization_success.json`,
  `download_headers_plus_encoding_success.json` — raw bodies/headers passed
  through redaction, nothing dropped between wire and file. Future captures
  follow batch 3's form: pass the RAW response body
  (`serde_json::from_str::<Value>(&res.text().await?)`) through
  `capture_fixture()`, so nothing is lost between the wire and the file.
  The 6 typed-echo fixtures stay as-is (locked — do not re-record without a
  stated reason); decode-shape tests (T028) test what the struct accepts, live
  gates arbitrate the wire.
- **Batch 4 (2026-12-02, T007 slice-4 gate) — RAW-value captures, curl
  probe form:** `start_large_file_success.json`,
  `get_upload_part_url_success.json`, `upload_part_success.json`,
  `list_parts_success.json`, `finish_large_file_full_file_info.json`,
  `list_unfinished_large_files_success.json`, `cancel_large_file_success.json`.
  One extra redaction fact from this batch: **live v4 `uploadUrl` embeds a
  `4_z*` path segment** — the location-key redaction (`uploadUrl`/
  `downloadUrl` → `"(redacted)"`) is mandatory, NOT cosmetic. The part-url
  fixture's `uploadUrl` was re-banked to `(redacted)` by the capture guard
  (identifier regex caught the hole before commit). Request-side naming
  asymmetry captured too: `list_unfinished_large_files` takes `namePrefix`;`
  b2_list_file_names` takes `prefix` (v4 `bad_request: unknown field` when
  crossed).
- **Batch 5 (2026-12-02, T008 slice-2 gate) — RAW-value captures, self-healing
  curl probe:** `upload_part_100mb_success.json`,
  `finish_large_file_105mb_success.json`,
  `upload_part_checksum_mismatch.error.json`. Captured in ONE live run:
  105,000,000-byte file, parts 100,000,000 + 5,000,000, end-to-end
  sha1(download) == sha1(local source); zero-leftover sweeps after
  delete/cancel. New laws banked: wrong `X-Bz-Content-Sha1` on a part →
  `400 bad_request "Checksum did not match data received"` (part NOT stored;
  same partNumber retried immediately with the correct digest succeeds);
  `b2_cancel_large_file` takes `fileId` only (v4 rejects `fileName`).
  Request-side mirrors (`calls.<call>.request`) in these fixtures are
  synthetic summaries (what was sent), not raw request captures — response
  bodies are RAW. Run guard: identifier regex + credential/bucket-name
  needle checks executed in-script BEFORE any tmp cleanup (custody), and
  re-run after commit on the banked files.
- **Curl captures**: hand-redact with the same table. JSON edits go through a
  parser (`python3 json` round-trip), never regex.
- **Amendment (2026-12-02, T007 slice-5 gate review):**
  `finish_large_file_success.json` envelope `bucket` label scrubbed to
  `"(redacted)"` — the capture predated the hardened identifier guard and
  shipped a partially-redacted label. Amended deliberately with this stated
  reason under the custody law; body values (sha1s, sizes, receipt fields)
  untouched. No other fixture contains the label (grepped all 16).
- **Naming**: `<call>_<variant>.json` — e.g. `get_upload_url_success.json`,
  `finish_large_file_fewer_than_2_parts.error.json`.
