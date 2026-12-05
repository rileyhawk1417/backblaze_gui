# T004 — Live validation campaign → behavior contract + locked fixtures

- **Status:** `folded` (2026-12-04, user call) — campaign batches 1/2 captured + contract doc v0 landed; remaining live-captures fold into the features that consume them (fold map below). Capture-once stays the LAW for anything a slice needs live-evidenced; no further dedicated campaign batches.
  - ✅ 30-page v4 reference pulled (`ca6f712`) + authorize-page corrections (`0335247`)
  - ✅ Batch-1 captures: `finish_large_file` pair (success + fewer-than-2-parts), dated + redaction-verified — **banked to disk but never committed ⚠️**
  - ✅ Six live-proven contract facts (finish ≥2 parts, `contentSha1:"none"` for large files, `contentMd5:null`, nested retention/hold, ms-epoch timestamps, SSE-B2 default) recorded in `docs/reference/README.md`
  - ✅ Error-path discovery: part-size failure modes (>5GB decimal 400, <2-parts finish 400)
  - ✅ Commit the batch-1 fixtures (lock law satisfied: `49a78a9`, `506240f`)
  - ✅ Happy-path trio + download-header captures 2026-11-29 (`get_upload_url_success`, `upload_file_success`, `get_file_info_success`, `download_file_by_id_headers_success`) — auto-captured, redacted at capture time via `REDACT_KEYS`
  - ✅ **Contract doc v0 drafted: `docs/contract_b2_behaviour.md`** (authority ladder, wire conventions, error envelope, 7 calls, `TODO(t004)` markers for unverified claims)
  - ✅ Batch-1 captures committed — **fold map below routes what remains**
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md) — needs the `b2-client` crate slot for the scratch harness

## Goal

The capture-once step of the testing strategy (plan_review_01 D1): one-time live campaign against a real test bucket produces (a) answered verification checklists, (b) a written behavior contract, (c) locked fixtures including error paths.

## Approach

- Scratch harness only (raw HTTP via `curl`/one-off Rust bin — not the client crate; the client isn't written yet).
- Execute the full **D1 Phase 0/1 checklist** and the **D5 semantics list** from `plan_review_01.md`: checksum policy (SHA1 vs CRC32c, per-part), part sizes from `b2_get_account_info`, auth token lifetime + mid-transfer re-auth, upload/part URL lifecycle, 429/503 + Retry-After, Unicode key normalization (NFC/NFD), download authorization tokens, `b2_delete_file_version` vs hide markers, copy (`b2_copy_file`/`b2_copy_part`) constraints, quota fields.
- Capture **request/response pairs as fixtures** into `crates/b2-client/tests/fixtures/` — success *and* error paths (401 expiry, 429, part failure, checksum mismatch). Every fixture records its **capture date** (version-pinning per the round-2 drift analysis). Fixtures are **locked**: change only by deliberate re-record with a stated reason.
- Write findings into `docs/contract_b2_behaviour.md` (the behavior contract; the source of truth mocks project from) and tick/annotate the checklists in `plan_review_01.md`.
- Cross-check oracle: run aws-cli or rclone against the same bucket via an S3 key for checksum/encoding comparison.

## Fold map (2026-12-04, user-locked)

Remaining TODO(t004) items ride the slices that consume them — the campaign is closed.

| Remaining item | Rides |
| --- | --- |
| Full authorize fixture (facts are harness-printed, lack a file) | T013 add-connection live-validation slice |
| bad-bucket error capture | T013 connect/attach validation |
| `expired_auth_token` 401 | M3 auto-re-auth/error slice (T007/T008) |
| 429 + Retry-After | M3 retry/backoff slice (T007/T008) |
| checksum-mismatch 400 on a corrupted part | M3 retry/error slice (T007/T008) |
| 7000-byte header limit + forbidden/aliased set | T014/T015 if custom headers ever surface |
| `Range` + download-authorization-token | T019 download UX |
| create-bucket duplicate-name error | T016 bucket management |
| upload-URL lifetime/reuse | moot — client law is fresh-URL-per-attempt (T010); doc-sourced stands |

## Done-conditions

- [x] Checklist items evidence-backed or explicitly routed via the fold map above
- [x] `docs/contract_b2_behaviour.md` exists with the captured behaviors (v0; live lines keep landing per-slice — the slice-driven evidence stream became the better capture engine)
- [x] Fixture set captured with capture dates (batch-1/2 locked: `49a78a9`, `506240f`)
- [ ] External oracle cross-check — folded: run inside whichever task first makes S3-API behavior load-bearing (none planned); skip until then

