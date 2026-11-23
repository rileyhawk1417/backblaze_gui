# T017 — Version history, restore, permanent delete

- **Status:** `not-started`
- **Milestone:** M4 ([index.md](../index.md))
- **Depends on:** [T014](T014-browse-ui-cache-rules.md), [T007](T007-client-auth-session-core-calls.md) — version listing + delete-version calls

## Goal

Users view historical versions, restore previous ones, and permanently delete where authorized — semantics per the D5 verification (plan §9 advanced list).

## Approach

- Version list per key (paged; hide-marker rows handled per T004).
- **Restore semantics from the T004 verdict:** restore = copy-into-place + explicit decision whether the newer version is kept or deleted (D5 point 4 — decide in-task per contract, surface to user).
- Permanent delete: capability-gated (`AppCapabilities.version_management`), confirm-heavy UX, shows storage-won estimate.
- All destructive ops name the exact thing being destroyed in human terms (§1).

## Done-conditions

- [ ] Version list/restore/permanent-delete verified against real bucket including re-listing truth
- [ ] Restore behavior matches the recorded D5 verdict exactly (contract-checked, not re-invented)
- [ ] Capability gate proven: disabled capability hides + backend refuses

