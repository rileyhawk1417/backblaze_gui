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
- **Decision (2026-12-02, user) — secret model:**
  1. **Keyring primary when present** (dev desktop verified: gnome-keyring Secret Service live, `secret-tool` available). Per-connection entries; zero unlock prompts — the login session owns the key.
  2. **Opt-in save** at connect time; declined → **loose connection** (memory-only, slice-1 behavior). UI states loose connections don't auto-resume after restart (T011 caveat, user-approved).
  3. **Fallback (no keyring):** single master passphrase + argon2 KDF + chacha20poly1305 (or `age`); loud degraded event per D4; recovery = re-enter keys (documented).
  4. **Per-connection passphrases rejected** — N prompts, N failure points; per-connection *entries* scale fine (realistic target is a handful of connections).
  5. **B2-side least privilege is guidance, not enforcement:** connection-form copy recommends bucket-restricted keys; manage-keys UI deferred (stretch).
  6. **Android (T022 platform work; interface only now):** vault trait stays backend-agnostic. Expected pattern (user direction: biometric or passphrase): app-private ciphertext + Keystore-bound AES-GCM key, gated by BiometricPrompt with device-credential (passphrase/PIN) fallback. "Encrypt the key to local storage" done properly = the Keystore pattern, not a hand-rolled file. Decided during T022, not here.
- **Degraded mode is loud:** when only the fallback is available, emit an app event the UI must surface (D4: surfaced, not silent).
- Vault API shape: store/fetch/delete by connection id; plaintext never touches the DB (test with T006).
- **User direction banked (2026-12-02, T012 start):** dev/testing uses env-var credentials (already how the harness runs); later the goal is OS keyring storage so secrets "don't get leaked too easily within the app store" context. Keyrings differ per OS — a backup/fallback option must be considered up front (the encrypted-file fallback in D4 IS that backup; treat it as required design, not an afterthought).
- **Slice-1 debt registered here (T012):** the connection UI ships WITHOUT persistence and WITHOUT the vault — key material lives only in Rust memory for the process lifetime, entered via env prefill or manual field. No plaintext on disk. The vault (this task) replaces the handoff point; the UI's connect form must be reviewed against the vault API before M3 close.

## Done-conditions

- [ ] Secrets persist via keyring on the dev desktop; encrypted-file fallback verified with no keyring service
- [ ] Degraded-mode app event fires and is documented for the UI
- [ ] Master-vs-per-connection decision recorded with rationale
- [ ] Test: no secret bytes recoverable from the DB file

