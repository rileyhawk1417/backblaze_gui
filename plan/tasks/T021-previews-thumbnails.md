# T021 — Previews / thumbnails (stretch)

- **Status:** `not-started`
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md), [T011](T011-durable-checkpoints-resume.md)

## Goal

Image previews in the browser with a **documented** strategy — B2 has no server-side resizing, so the cost model is explicit (minor gap).

## Approach

- Decide in-task and record: ranged-fetch thumbnails vs full download for small files vs **thumbnail cache keyed by file ID + ETag** (likely winner for photos — review doc's stated preference).
- Desktop-first; reuse for Android photo grid later (T023). Scope cap: images only initially; documents/text later if cheap.
- Cache lives under the app cache dir; size-capped, LRU-evicted; ETag check beats re-fetch.

## Done-conditions

- [ ] Photo folder renders grids without downloading every full file (cache hit path verified)
- [ ] Cache eviction real (bounded dir size)
- [ ] Strategy decision + rationale recorded in the task file (open question 4 in index closes here)



Thumbnails DEFERRED (2026-12-07 morning, user) — strategy discussion (open question 4)
still owed, now with a required agenda item: **user-facing cache clearing** for the
thumbnail cache (a settings affordance), alongside the ranged-fetch-vs-full-download call.
