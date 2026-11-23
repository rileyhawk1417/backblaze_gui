# T018 — Search (three-tier semantics)

- **Status:** `not-started`
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T006](T006-local-db-foundation.md), [T014](T014-browse-ui-cache-rules.md)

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

