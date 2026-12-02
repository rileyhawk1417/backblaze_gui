# T008 — B2 client: multipart large files + checksum policy

- **Status:** `done` + **gate-reviewed pass** (2026-12-02 — slices 1–2 landed, docs folded same day; done-conditions all met with live evidence)
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T007](T007-client-auth-session-core-calls.md) — session/auth + small-file path must exist (T007 complete)

## Goal

Large-file path in `b2-client`: multipart upload with per-part checksums, part lifecycle management, and resume-friendly state exposure for the engine (T010/T011).

## Approach

- Calls: `b2_start_large_file`, `b2_get_upload_part_url`, `b2_upload_part`, `b2_list_parts`, `b2_finish_large_file`, `b2_cancel_large_file` (all landed slice 4 of T007).
- Part sizing policy from the T004-measured tier sizes — `plan_large_parts` enforces contiguous 1..n and the wire caps.
- Part URL re-acquire on failure, pinned as the T010 engine policy (mock-proven).
- Resume-friendly state: `list_parts_all(file_id)` → ascending `Vec<UploadPartReceipt>`; T011 persists this — no new API invented.
- `b2_copy_part` stays out of scope per the T004 measured constraint.

## Done-conditions

- [x] Multipart upload of a >100 MB test file succeeds against the live bucket once (final live validation of this path) — **met 2026-12-02 (slice 2):** 105,000,000 bytes live, parts 100,000,000 + 5,000,000, end-to-end `sha1(download) == sha1(local source)`, zero-leftover sweeps clean. Batch-5 fixtures: `finish_large_file_105mb_success.json`, `upload_part_100mb_success.json`.
- [x] Part failure → re-acquire → continue verified via fixture — **met twice:** mock (`error_flows::part_url_reacquire_after_failure_then_continue` — upload-token 401 fatal per-call, re-acquire replays an identical request, same part succeeds, zero authorize) and live (`upload_part_checksum_mismatch.error.json` — 400 `bad_request` on a wrong `X-Bz-Content-Sha1`, part NOT stored, same partNumber re-uploaded successfully).
- [x] Incomplete large-file state (id + parts) queryable/introspectable for T011 persistence — **met (slice 1):** `B2Session::list_parts_all(file_id)` pages `nextPartNumber → startPartNumber` and returns one ascending `Vec<UploadPartReceipt>` (wire id + full part set, verbatim shapes); `plan_large_parts`/`finish_sha1_array` cover planning/finishing. T011 wraps this; nothing new invented.

## Slices (landed)

- **Slice 1 (2026-12-02, `8ca3a9d`):** `plan_large_parts` (filling layout, contiguous 1..n, rejects ≤1-part content, >10,000 parts, recommended < minimum), `finish_sha1_array` (sort + contiguity + ≥2-parts guard), `ListPartsParams` + `list_parts_all` paging collector (non-terminating pagination → `InvalidResponse`), plus mock proofs for paging order and the re-acquire law.
- **Slice 2 (2026-12-02, `0a33878`):** live >100MB validation + batch-5 fixtures (see done-conditions).

## Measured laws (2026-12-02 account tier)

- `recommendedPartSize` 100,000,000 · `absoluteMinimumPartSize` 5,000,000 — a 100MB part is accepted; a 5MB second part and a 1KB last part are wire-legal (T004).
- Wrong `X-Bz-Content-Sha1` on a part → `400 bad_request`, message `Checksum did not match data received` — NOT a b2-specific code. The part is not stored; the same `partNumber` retried with the correct digest succeeds immediately.
- `b2_cancel_large_file` takes `fileId` only (v4 rejects `fileName`); `b2_delete_file_version` takes both.
- Assembled-file `contentSha1` is `"none"`; the finish response carries no parts array.

## Remaining

- None for implementation. Contract/task fold-in completed 2026-12-02 (`91dce74`).
- **GATE REVIEWED (user, 2026-12-02): pass.** Verdicts: `plan_large_parts` + error handling "quite sane"; welcomed that planning/failure-tracing lives in the backend instead of the frontend; `list_parts_all` noted as the way to trace which parts failed (feeds T011 resume + future UI surface).

