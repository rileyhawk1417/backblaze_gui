# T018 — Search (three-tier semantics)

- **Status:** `in-progress` (s1+s2 landed; tier 3 + polish remain)
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T006](T006-local-db-foundation.md), [T014](T014-browse-ui-cache-rules.md)

## Progress

- **s1 — tier-2 data layer + bridge (LANDED, `e7e37ef`):** `search_objects_substring` on `object_cache` (Rust-side Unicode casefold — SQLite `LIKE` folds ASCII only); `search_cached` in `app-core/src/search.rs` carries the `bucket_cache.last_listed` stamp age (`None` = never listed), honest truncation at limit+1, `SEARCH_RESULT_CAP = 200`; whitespace query → empty answer, still truthful. Bridge: `SearchHitDto`/`CachedSearchDto` + `search_bucket_cached` (+2 tests). sha1 deliberately dropped from search hits — search never digest-matches. Unblocked FRB regen with full-path `#[flutter_rust_bridge::frb(ignore)]` on the headless C-ABI seams (FRB 2.13.0 cannot parse Rust-2024 `#[unsafe(no_mangle)]`). app-core 208 · bridge 21 · clippy 0 · flutter green.
- **s2 — tier-1 filter + tier-2 results UI (LANDED, `2833a7e`):** one field in the FilesPane; editing filters the current folder under a scope note ("this is NOT the whole bucket"), Enter/icon escalates to `searchBucketCached`; results card speaks the cache age (or the never-listed sentence), declares truncation, names deep search for absence, tap-through opens the hit's folder and closes the card; breadcrumbs hidden while results are up; `Ctrl+F`/`⌘F` focuses. Empty ≠ absence asserted on all screens (+5 tests, suite 123).
- **s3 core — deep-walk engine + service (LANDED, `e345ef5`):** the tier-3 core landed in app-core as a DEDICATED SERVICE, not an engine job — a recorded deviation: the deep walk streams its own progress to the UI and cancels between pages, which needs a standalone event channel, not the transfer engine's job registry (a job that never moves bytes would fake the Transfers view). `walk_deep` (browse.rs) streams one `WalkEvent` per page with honest progress, excludes hidden listings, caps pages (1000) and hits (2000) — both caps declared in the `Done` event — checks cancel at the loop top, and fails loud on fetch errors; `deep_search.rs` over it carries the `BucketBusy` gate, one-shot `take_events`, cancel-as-truth on finished jobs, terminal STATE stamped BEFORE the terminal event, and a best-effort cache commit on completion (`replace_objects_under_prefix` + `stamp_now_if_missing` — broken db never wedges the worker); `stamp_now_if_missing` seeds a rowless bucket so a completed walk never reads as "never listed" in tier 2; `Connection::deep_fetcher` rides the real session for the bridge seam. 12 new tests (+ the two flake fixes this landing uncovered: the all-skipped test now wipes leftover transfer tables before its virgin-engine assert — T016 boot repair replays unsettled batch children — and `open_lazily` forces the singleton open before poisoning `TEST_DB_PARENT`, killing a 38-failure cascade). app-core **220** ×3 sweeps green (keyring roundtrip excluded — it blocks on the desktop's pending Secret Service prompt; HARD STOP, user-owned). Remaining: UI against a pure-Dart seam, bridge wire-up (`take_events` → StreamSink, T013 fire-and-forget cancel law), s4 polish.

## Slices remaining

- s4 — polish: result type column, keyboard nav, deep-search launcher wiring in the results card.

## Goal

Search that behaves predictably on an API with **no server-side search** — scoped by the agreed tier model, never lying about completeness.

## Approach

- Tier 1: filter current folder (cached, instant).
- Tier 2: bucket-wide over cached listings (fast, labeled "cached results", freshness shown).
- Tier 3: "deep search" — on-demand full bucket listing with progress + cancel (engine job; big buckets take time — honesty bar per §1: show real progress, allow stopping).
- Results: name/type/size/date, click-through to location; keyboard shortcut from §11.

## Done-conditions

- [ ] Tier 3 deep search over a >5k-object bucket completes with live progress and cancel works
- [ ] Tiers distinguished in UI (no false "that's all there is" for cached-scope results)
- [ ] Search results stale-safe: deleted-elsewhere objects don't ghost (freshness rule)

