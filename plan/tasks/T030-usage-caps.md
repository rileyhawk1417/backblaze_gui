# T030 — Usage & caps surface (app-counted wire usage, honest cap guardrails)

- **Status:** `s1 code landed 2026-12-08 (live numeric proof rides the T028 legs)`
- **Milestone:** M4
- **Depends on:** [T006](T006-local-db-foundation.md), [T010](T010-transfer-engine.md), [T012](T012-bridge-surface-app-shell.md), [T029](T029-download-ux.md) (config-card pattern)

## Why (the wall it answers)

2026-12-08 live finding (T028 restore leg): the account's **daily download cap** is
exhausted by a single big verify leg → `b2_copy_file` 403 `download_cap_exceeded`
mid-flight. The UI today has zero visibility into this: the first symptom of a spent
cap is a failed verb with a one-line sentence. Backblaze will not help:

- **"B2 has no usage or billing API for a normal account"** (research 2026-12-08: infrawrench
  + b2stats both exist ONLY because the native API lacks it; caps are console-only,
  set on the Caps & Alerts page; Partner/Org usage reports are a separate product).
- The only live-caps lane is scraping `secure.backblaze.com` with the **account email +
  password** (b2stats) — never with B2 app keys. That is a parked lane (s3): account
  credentials in vault, TOTP handling, terms surface — user decision required.

So the app **counts what it sends itself** (honest, app-only), lets the user declare
their own daily download cap (a number from the console page), and turns cap-exceeded
errors into loud, friendly state instead of a generic sentence.

## Slices

- [x] **Slice 1 — ledger + today card — LANDED 2026-12-08** (code; live numbers pending):
  `daily_usage` table (day PK; upload/download/copy bytes, deleted objects; upsert per
  UTC day) — Step 6 migration in schema.rs (nine tables now; schema tests updated).
  **Implementation delta vs the sketch above:** the ledger hooks ride `DbHistory.record`
  (engine/history.rs), NOT a `JobOutcome::Completed` hook in core.rs — the history sink
  already reaches every settle with the db in hand, outside the jobs lock, inside the
  settle transaction, so the engine stays usage-blind and there is no second call site
  to forget. Lane map: upload→up, download→down, copy_move/copy_large/trash_delete→copy
  (server-side), perm_delete→+1 deleted object; unknown kinds + zero-delta settles mint
  NO day row (absent day = the card's zero state). Bridge `UsageDayDto` (u64→BigInt,
  numbers law) read via `Database::usage_days(days)` (best-effort empty on db failure,
  mirroring list_transfer_history). Flutter `_UsageSection` card on the Connection page
  inside the CONNECTED block (an offline shell never touches the db bridge):
  newest-day-first lines "↑ X  ↓ Y  (+Z server-side, N deleted for good)", loads on
  first build (gate-card pattern), `AppState.refreshUsage` also re-fires on every
  completed transfer event. Tests pin: completed-only counting, additive lanes,
  perm-delete +1s, failed/cancelled count nothing, ordering/limit, empty-card honesty,
  explainer sentence ("apps can't read that"). Suites: flutter **+111** · app-core
  **200** · bridge 18 · clippy -D warnings 0 · fmt/analyzer clean. **Honest caveats:**
  (1) retry double-moved bytes still count the final pass once (over-count per lane
  attempt is invisible to the ledger — unchanged from the design note); (2) ~~a download
  planned with UNKNOWN size (planned total 0) under-counts — actual-receipt bytes would
  fix it in s2+~~ **FIXED 2026-12-09 — see live-leg block below**; (3) live numeric proof rides the T028 legs: the cap-blocked legs
  landed no bytes today, so the first real numbers appear when the waiter's reset
  probe fires (upload+copy lanes).
- [x] **Slice 2 — user cap + guardrails + sentences — LANDED 2026-12-08** (`497369a`):
  pref `download.daily_cap_bytes` rides its own seam (`get/set_daily_download_cap`,
  bridge `config_surface.rs`) while the cap-hit day stamps the generic config seam
  (`download.cap_hit_day` — a state marker, not a config value). GB = console units
  (whole-GB editor, digits-only field; junk read as unset so a malformed pref never
  wedges the card). Card states: reading… → unset explainer → `% of your N GB cap`
  with warn ≥80% ("Over 80% of the cap — the wall is getting close.") and loud ≥95%
  ("Cap nearly gone — hold off big downloads until the reset.") — color is never the
  message; sentences carry it. `error_sentences`: `download_cap_exceeded` gets its own
  reset sentence (pinned verbatim; blank-failure loop extended). Cap-hit day stamp
  rides the event path: `AppState.maybeStampCapHit` hooks `TransferEventDto_Failed`
  (substring match inside the engine's raw rendered failure — the wire code survives
  verbatim, so the matcher is a plain substring), best-effort pref write, in-memory
  day always wins display, next failure retries the stamp. Tests pin: unset explainer,
  40% no guardrail, exactly-80% warn-not-loud, 96% loud sentence, GB save →
  `250 GB = BigInt 250e9` write, cap-hit stamp from a mid-flight failed event,
  sentence verbatim. Suite receipt: flutter **+118** · app-core **201** · bridge 18 ·
  b2-client 51 · clippy -D warnings 0 · fmt/analyzer clean. Live reset-convention
  observation still pending (the T028 waiter's 30-min probe is the sensor — recorded
  into the contract doc when it fires).
- [ ] **Slice 3 (PARKED indefinitely — user decision 2026-12-10, user owns the thread):** live caps/usage
  remains out of the app. The lane review (A in-product scrape / B harness-only receipt /
  C usage-report import) closed WITHOUT a pick: the user confirmed there is NO official or
  true way to fetch account usage via the native API — anything the app emulates or scrapes
  is a stale, brittle approximation that cannot beat the dashboard's own metrics, which stay
  the single source of truth. The user is exploring other approaches on their own; if one
  materializes it re-opens as a fresh research note here. Until then the s2 card (declared
  cap + app-counted wire bytes + cap-hit stamp from engine failures) IS the product surface,
  and the card's honesty line already says app-counted ≠ account-wide.
- [x] **Docs:** contract doc gains the cap-interaction line's UI sibling (what the app
  shows when the cap wall appears) — LANDED 2026-12-09 under the T028 restore-trust
  bullet; board sweep rides the task-file commit.

## Live-leg receipt (2026-12-09 — real push/pull of MANIFEST.md)

- **Upload lane counts live:** 4 settles of 10142 B → `daily_usage` 2026-12-08
  `upload_bytes = 40568` (sqlite read of `app.db`, exactly 4× the settled rows).
- **Download lane bug proven then fixed:** the real pull (job 50048, MANIFEST.md,
  10142 B received) settled `completed` with `total_bytes = 0` — s1 caveat (2) made
  real. Root cause: `summary_of` filled downloads from `spec.bytes_total()` (planned
  0 by law). Fix (engine/history.rs + core.rs settle sites): the settle now carries
  the engine's absorbed `bytes_done` — the Downloaded receipt's received size — so
  history keeps truth; 0 stays 0 only when no settled count exists (hostless). Tests:
  summary-level (completed download carries received size, 0-fallback honesty) +
  engine end-to-end via CaptureSink (fake DownloadFile settle → row total 25 B).
  Suites: app-core **203** (+2) · clippy -D warnings 0 · fmt clean. The running app
  picks it up on next rebuild; ledger counting for future pulls is proven at engine
  level — one post-rebuild pull re-proves it end-to-end when convenient.

## Done-conditions

- [x] Usage card shows nonzero real numbers after a live transfer — upload lane
  proven live (2026-12-08 `upload_bytes = 40568` in `app.db` after the MANIFEST.md
  pushes); download lane fixed at the settle seam 2026-12-09 (receipt bytes ride
  history now) — engine-proven, next real pull re-proves the card end-to-end
- [x] Cap unset → card stays pure-usage; cap set → % + threshold colors unit-tested
  (s2 tests pin the explainer copy, no-guardrail <80%, warn at exactly-80%, loud ≥95%)
- [x] `download_cap_exceeded` maps to the reviewed sentence (unit test pins it)
- [x] Cap-hit-today state is proven by a fixture-mocked engine error, not only live
  (s2 receipt: mid-flight failed TransferEventDto_Failed stamps `capHitDay`)
- [x] s1–s2 suites green: app-core + bridge + flutter tests, clippy 0, fmt, analyzer
  (s2 landing receipt; re-proven live 2026-12-09 — app-core 201, bridge 19, flutter +118)

## Non-goals

- No scrape lane code without the s3 user decision. No cost estimation (caps are
  monetary-adjacent; pricing drift lives server-side — we show bytes, not dollars).
- No per-bucket usage breakdown (day-lane totals only; split by bucket = future ask).
