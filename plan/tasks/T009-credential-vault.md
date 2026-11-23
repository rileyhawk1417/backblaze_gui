# T009 — Credential vault per D4

- **Status:** `not-started`
- **Milestone:** M1 ([index.md](../index.md))
- **Depends on:** [T006](T006-local-db-foundation.md) — DB stores references, vault owns secrets

## Goal

Secret storage layer in `app-core`: OS-native storage when present, passphrase-encrypted fallback when not (D4). Decides the open master-vs-per-connection secret question.

## Approach

- **Keyring when present:** Linux Secret Service, Windows Credential Manager/DPAPI, Android Keystore-backed APIs (Android implementation deferred to T0022's platform work; interface defined now).
- **Fallback (Linux headless/bare WM):** encrypted file with a passphrase entered at connection setup (option 2 of D4). Crypto: `argon2` KDF + `chacha20poly1305` (or `age`) — no hand-rolled primitives.
- **Sub-decision to make here:** single master secret vs per-connection secrets — weigh recovery UX (losing one secret shouldn't nuke all connections) vs friction. Record the decision + rationale in the task file.
- **Degraded mode is loud:** when only the fallback is available, emit an app event the UI must surface (D4: surfaced, not silent).
- Vault API shape: store/fetch/delete by connection id; plaintext never touches the DB (test with T006).

## Done-conditions

- [ ] Secrets persist via keyring on the dev desktop; encrypted-file fallback verified with no keyring service
- [ ] Degraded-mode app event fires and is documented for the UI
- [ ] Master-vs-per-connection decision recorded with rationale
- [ ] Test: no secret bytes recoverable from the DB file

