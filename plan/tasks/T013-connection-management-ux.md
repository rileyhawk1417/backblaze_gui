# T013 — Connection management UX

- **Status:** `design pass started` (2026-12-04 — user-locked decisions below; implementation slices next)
- **Milestone:** M3 ([index.md](../index.md))
- **Depends on:** [T012](T012-bridge-surface-app-shell.md), [T009](T009-credential-vault.md), [T006](T006-local-db-foundation.md)

## Design decisions (2026-12-04, user-locked)

- **Edit = re-validate + re-saves** (keep friendly name; key id + key are the only editable materials).
- **Forget = two-step destructive confirm, then HARD forget:** (1) "are you sure" window; (2) warnings + typed confirmation of the bound bucket's name (restricted keys are usually bucket-bound; fallback = the connection's friendly name when no bucket is bound) — then delete vault entry + connection rows. The confirm carries the durable-job warning: unfinished jobs for that bucket stay on disk and RESUME if a connection to the same bucket is re-added (T011 recovery); delete them in the Transfers page separately if unwanted.
- **Capabilities shown RAW** (no translation): admin-gated surface, not user-gated; one plain-language line explains the list once (§1 philosophy) — the vocabulary itself stays B2's.
- **Vault = keyring-primary-only with a placeholder** for the encrypted-file fallback (the T009 seam stays, nothing designed on it here). Desktop assumes keyrings; mobile (T022) gates the vault behind biometrics + device password — recorded there, not here.
- **Dev-creds prefill = dev-only flag**, no CLI exposure; a CLI mode, if ever wanted, is its own rust crate — not the bridge.
- **Boot law untouched:** exactly-one-saved-connection auto-restores; multi-connection "selection" is an explicit UI attach, not a boot rule.
- **T011 tail inputs land elsewhere:** shared-bucket reconcile caution + large-download client-hash law = Transfers-UX candidates (T014/T015), not connection UX.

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

