# T009 — Credential vault per D4

- **Status:** in-progress (landed 2026-12-02 `41d63b6` — `SecretVault` in app-core: keyring primary live-proven on the dev desktop, argon2id + chacha20poly1305 file fallback, NullVault for loose; D4 degraded carrier `VaultOpen.degraded` (UI surfacing rider → T012 slice-3); restore seam `saved_credential`/`restore_connection`/`restore_saved_connections`; 8 tests incl. byte-level no-secret-into-DB sweep; all gates green — **gate review PASSED 2026-12-03 (user: "T009 is alright proceed")**)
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

- [x] Secrets persist via keyring on the dev desktop; encrypted-file fallback verified with no keyring service — live keyring roundtrip (`keyring_roundtrip_against_the_default_store`) + fallback proven offline (it touches no keyring by construction); wrong passphrase fails loud, vault stays readable
- [x] Degraded-mode app event fires and is documented for the UI — `open_vault` returns `VaultOpen::degraded` (loud carrier, mod-law documented); the UI hook that surfaces it is T012 slice-3
- [x] Master-vs-per-connection decision recorded with rationale (2026-12-02 block above)
- [x] Test: no secret bytes recoverable from the DB file — `stored_secret_never_reaches_the_db_file` sweeps `app.db` + `-wal` + `-shm` at the byte level

