# B2 API local references

Local copies for T004/T007 work. Sources are re-fetchable; see pins below.

## What's here

- `b2_api/` — all 30 pages (intro + 28 personal-use calls) as verified GFM markdown
  (2026-11-24). Method: article content pulled from Document360 JSON data islands
  (`\u003C`-escaped HTML string literals in `<script>`) via `.b2-docs-cache/` raw HTML, then
  pandoc → gfm. The intro page alone uses plain DOM extraction. Do not hand-edit; regenerate
  from the cache if needed.
- `b2sdk/` — clone of https://github.com/Backblaze/b2-sdk-python.
  **Pin:** commit `45be352` (2026-11-24). NOTE: main branch models API versions v0–v3 only;
  B2 Native API is at **v4** (prose docs are the v4 authority). Most useful files:
  - `b2sdk/_internal/raw_api.py` — every native call's request/response field names in one file
  - `b2sdk/_internal/raw_simulator.py` — Backblaze's own test simulator (model for our fixtures)

## Prose sources for v4 (verified 2026-11-24)

- `https://www.backblaze.com/sitemap.xml` — 2168 URLs, 143 `apidocs/*` (reliable index)
- `https://www.backblaze.com/llms.txt` — curated canonical page index (WORKS at root path;
  `/docs/llms.txt` and `/apisocs/llms.txt` serve SPA shells). Lists `https://www.backblaze.com/AGENTS.md`
  ("guidance for coding agents working with B2") — read next session.
- `https://backblaze-prod.us.document360.io/apidocs/<slug>` — D360 SSR host; serves per-page HTML
  with real content for most calls (b2raw2); some pages still shell.
- `llms-full.txt` 404s on both hosts. Page `.md` mirrors (404) unconfirmed.

## Our 30-page personal-use set

Slug list is `.b2-docs-cache/dl_list.txt` (28 calls + intro; groups/notification/partner/IAM/S3
excluded per scope decision). Excluded from the sitemap's 143 as: 4 group calls, 2 notification-rule
calls, partner/IAM/S3/assumerole/computer-backup pages.

## Re-extraction plan (next session)

1. Try REA browser tools: load a page in headless browser, extract rendered article text directly
   (skips all DOM guessing).
2. Fallback: D360 JSON data-island parsing (article content embedded server-side in page payload).
3. Fallback: html5lib parse of `.b2-cache` HTML + pandoc with div-unwrap (previous bug: unwrapped
   divs but forgot write step; length-threshold wrongly rejected div-soup pages whose real content
   sat in a script island).

## Empirical notes (learned 2026-11-24, verify at T004)

- **Realm = `https://api.backblazeb2.com`** (sdk `raw_api.py:47`; doc page; live verified).
  Subsequent calls go to the `apiUrl` returned by authorize — never back to the realm.
- **`b2_authorize_account` is GET + Basic auth** (documented; live verified). The SDK uses POST
  with an empty body, which the server still accepts for now — run both at T004.
- `b2_authorize_account.md` was rebuilt from DOM extraction (island conversion for that page
  lost the method banner); carries minor nav artifacts — call pages' params/returns/tables
  dominate the content either way.
- **`b2_finish_large_file.md` is hollow** (param tables lost in island extraction — verify via
  `b2sdk raw_api.py:698-707` / `raw_simulator.py:761`, or re-pull) and its sample-response API
  panel shows a `null` placeholder. Live capture (2026-11-26, fixture
  `crates/harness/fixtures/finish_large_file_success.json` + `*.error.json`):
  response is a **full upload-result object** (fileId/fileName/contentSha1/fileRetention/…).
  Contract facts: finish requires **≥ 2 parts** (single-part = 400 bad_request); last part may
  be small; assembled file's `contentSha1` = literal `"none"` (per-part SHA1 is the
  verification path); `contentMd5` may be null; `fileRetention`/`legalHold` use the nested
  `{isClientAuthorizedToRead, value}` shape; `uploadTimestamp` is ms-epoch u64; SSE-B2/AES256
  applies by default with no request headers.
- Doc sample-response panels can render `null` placeholders when unfilled — don't read them
  as the contract; cross-check page prose + sdk + live capture.

## Rules

- `b2_api/` md files: regenerate, don't hand-edit; then commit as one clean batch.
