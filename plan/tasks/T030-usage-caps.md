# T030 — Usage & caps surface (app-counted wire usage, honest cap guardrails)

- **Status:** `s1 in-progress (started 2026-12-08)`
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

- [ ] **Slice 1 — ledger + today card:** `daily_usage` table (day PK; upload/download/copy
  bytes, deleted objects; upsert per UTC day). Ledger hooks at the engine's
  `JobOutcome::Completed → JobState::Done` transition (core.rs ~:1818) — count once per
  terminal completion, by spec lane (upload→up, download→down, copy/move/trash→copy,
  perm-delete→deleted). Bridge `UsageSurfaceDto` (today + trailing 7 days). Flutter card
  on the Connection page: "Wire used today: ↑ X ↓ Y (+ Z server-side)" + 7-day mini list.
  Counters are ADDITIVE on Completed only — a job that retries counts its final pass
  (duplicated bytes across attempts are honest over-counts; note in the card's explainer).
- [ ] **Slice 2 — user cap + guardrails + sentences:** config pref `dailyDownloadCapBytes`
  (T029 get/set pref pattern; empty = unset). Card renders "of your N GB cap: M%"; colors
  warn ≥80%, loud ≥95%. `error_sentences`: `download_cap_exceeded` gets its own sentence
  ("Backblaze has cut us off until your daily cap resets — usually by midnight UTC.
  Finishing transfers waits; nothing is lost.") + unit test; cap-hit detection stamps the
  day so the card shows "cap hit today" (a state, not just an error line). The T028
  waiter's cap-reset probe (var/run/20261208/trash-legs/loop.log) is our live sensor for
  the ACTUAL reset convention — recorded into the contract doc when it fires.
- [ ] **Slice 3 (PARKED — user decision):** live caps/usage via the console scrape lane
  (account email+password in vault, TOTP possible, ToS surface). Only worth touching if
  the user asks for TRUE account-side numbers; app-counted truth is the default.
- [ ] **Docs:** contract doc gains the cap-interaction line's UI sibling (what the app
  shows when the cap wall appears). Board sweep on landing.

## Done-conditions

- [ ] Usage card shows nonzero real numbers after a live transfer (the T028 legs count!)
- [ ] Cap unset → card stays pure-usage; cap set → % + threshold colors unit-tested
- [ ] `download_cap_exceeded` maps to the reviewed sentence (unit test pins it)
- [ ] Cap-hit-today state is proven by a fixture-mocked engine error, not only live
- [ ] s1–s2 suites green: app-core + bridge + flutter tests, clippy 0, fmt, analyzer

## Non-goals

- No scrape lane code without the s3 user decision. No cost estimation (caps are
  monetary-adjacent; pricing drift lives server-side — we show bytes, not dollars).
- No per-bucket usage breakdown (day-lane totals only; split by bucket = future ask).
