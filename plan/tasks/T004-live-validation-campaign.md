# T004 — Live validation campaign → behavior contract + locked fixtures

- **Status:** `in-progress` (2026-11-29)
  - ✅ 30-page v4 reference pulled (`ca6f712`) + authorize-page corrections (`0335247`)
  - ✅ Batch-1 captures: `finish_large_file` pair (success + fewer-than-2-parts), dated + redaction-verified — **banked to disk but never committed ⚠️**
  - ✅ Six live-proven contract facts (finish ≥2 parts, `contentSha1:"none"` for large files, `contentMd5:null`, nested retention/hold, ms-epoch timestamps, SSE-B2 default) recorded in `docs/reference/README.md`
  - ✅ Error-path discovery: part-size failure modes (>5GB decimal 400, <2-parts finish 400)
  - ✅ Commit the batch-1 fixtures (lock law satisfied: `49a78a9`, `506240f`)
  - ✅ Happy-path trio + download-header captures 2026-11-29 (`get_upload_url_success`, `upload_file_success`, `get_file_info_success`, `download_file_by_id_headers_success`) — auto-captured, redacted at capture time via `REDACT_KEYS`
  - ✅ **Contract doc v0 drafted: `docs/contract_b2_behaviour.md`** (authority ladder, wire conventions, error envelope, 7 calls, `TODO(t004)` markers for unverified claims)
  - ⬜ Error-path captures (401 expiry, 429 rate-limit, checksum mismatch, bad bucket) + the TODO(t004) items in the contract doc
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

## Done-conditions

- [ ] Every checklist item has an evidence-backed answer or is marked "unanswerable, revisit at T008/T016"
- [ ] `docs/contract_b2_behaviour.md` exists with the captured behaviors
- [ ] Fixture set captured with capture dates (incl. error paths)
- [ ] External oracle cross-check run and any disagreements recorded

