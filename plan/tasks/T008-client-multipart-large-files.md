# T008 — B2 client: multipart large files + checksum policy

- **Status:** `not-started`
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T007](T007-client-auth-session-core-calls.md) — session/auth + small-file path must exist

## Goal

Large-file path in `b2-client`: multipart upload with per-part checksums, part lifecycle management, and resume-friendly state exposure for the engine (T010/T011).

## Approach

- Calls: `b2_start_large_file`, `b2_get_upload_part_url`, `b2_upload_part`, `b2_list_parts`, `b2_finish_large_file`, `b2_cancel_large_file`.
- Part sizing from `recommendedPartSize`/`absoluteMinimumPartSize` as **measured in T004** (account-tier reality, part-count caps).
- Per-part checksums per the T004 verdict; part URL re-acquire on failure.
- Expose a resume-friendly internal state (incomplete large file id + uploaded part list) the engine can persist — T011 consumes this; don't over-invent API here.
- `b2_copy_part` constraints honored as measured in T004.

## Done-conditions

- [ ] Multipart upload of a >100 MB test file succeeds against the live bucket once (final live validation of this path)
- [ ] Part failure → re-acquire → continue verified via fixture
- [ ] Incomplete large-file state (id + parts) queryable/introspectable for T011 persistence

