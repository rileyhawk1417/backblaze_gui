# T013 — Connection management UX

- **Status:** `not-started`
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T012](T012-bridge-surface-app-shell.md), [T009](T009-credential-vault.md), [T006](T006-local-db-foundation.md)

## Goal

Users can add/edit/select/remove B2 connections non-technically (plan §7), including restricted application keys, with degraded-mode honesty.

## Approach

- Add-connection flow: application key + key id entry (or `authorize_account` live validation), friendly name, connection status.
- Support **restricted keys**: surface the key's capabilities (buckets/prefix scope) as read-only info so users know limits without understanding B2 (plan §7: "wherever possible").
- Vault integration per T009 decision (degraded-mode banner when keyring is absent on Linux).
- Non-technical language throughout: no "S3", no "application key" jargon without an explanation line (§1 philosophy).
- Per-connection status + last-used/last-refreshed shown from DB (T006).

## Done-conditions

- [ ] Add/edit/delete connection works against a real account (validation round-trip)
- [ ] Restricted key with narrower scope connects and its limits are visible in the UI
- [ ] Degraded-mode (no keyring) path shows the loud, persistent notice (D4)

