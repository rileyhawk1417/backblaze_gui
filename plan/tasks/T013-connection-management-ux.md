# T013 — Connection management UX

- **Status:** `slice 2 landed 2026-12-05` — 1a seam (`1ed2d54`) + 1b bridge/UI (`fbc6115`) + 2 add/edit live-authorize form (`f48f576`): bridge `VaultHandle::forget_connection(connection_id, engine_connection_id)` replaces the older swallowing forget — one rust op = detach-if-live → vault → db, `ForgetOutcomeDto` (detached/secret/rows/warnings) rides to dart, `SavedConnectionDto` gains `bucket_name`; flutter rows = locked verb menu (Use here / Re-check key / Forget…), live-row marker + disabled Use-here, boot-law footer, dev-prefill badge, two-step forget dialogs (typed word = bucket name first, friendly-name fallback), `liveConnectionId` tracked in AppState. Slice 2: row tap → edit mode (key id + friendly name locked, CTA = Re-check key; empty key re-checks stored, typed key re-validates + re-stashes), save = live authorize round-trip first, `authRejected` → friendly rejected card (exact B2 401 kept for the record), restricted-scope result card (`allowed.buckets` v4 wire shape + bucketId/bucketName tolerance, names resolved through the fetched bucket list) + raw capability chips + explainer, fallback passphrase in Advanced expander; T004-fold captured live: `authorize_success`/`authorize_bad_key`/`get_upload_url_bad_bucket` (harness s2 mode, redact set now 10 keys). 6 new page widget tests; offline everywhere (no keyring, no live connect in CI). Remaining impl: nil — S3 landed, keyring-dependent live gate CLOSED 2026-12-09 (see receipt at top of Done-conditions)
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

## Design pass (2026-12-04) — page sketches (for review)

Non-technical rule throughout (brief §40, §325): no S3/API jargon without an explanation line; never assume one account/bucket/key.

### S1 — Connections page (grows the existing ConnectionPage)
- **Top card** = the selected connection's live status (connected/disconnected, short account id, RAW capability chips) — today's "Connected account" card keeps this role.
- **"Your connections" list**: rows = friendly name, masked account id, bound bucket (if restricted key), last-used (T006); row menu: **Use here** / **Re-check key** / **Forget…**.
- **Footer line, one sentence:** "When exactly one connection is saved, this app quietly reconnects it at launch." — the boot law, surfaced instead of hidden.
- Keyring-absent (D4): persistent loud banner pinned above the list + Save/Re-check disabled; never a silent fallback.
- Dev-only flag active: small badge "dev prefill" next to the form — nothing in release builds.

### S2 — Add / Edit connection (one form, two modes)
- Fields: **Account key ID**, **Application key**, **Connection name** (suggestion = key id). "Backblaze account" framing, never "API key".
- **Save = live authorize round-trip first** (progress state on the button), then vault stash + row. Rejected → friendly error card: "That key was rejected. Re-copy it from the Backblaze website" (+ one-line plain-translation of the exact B2 code).
- **Edit mode:** friendly name locked (re-validate + re-save law), CTA **Re-check key**; success re-stashes the key and stamps last-used.
- **Restricted-key result card:** "This key works with: <bucket(s)>" + "What it can do here:" RAW capability chips + one explainer line ("These words come from Backblaze — they describe what this key is allowed to do.").
- Fallback passphrase field moves into an **Advanced** expander with a placeholder note (keyring-first law; T009 seam parked).

### S3 — Forget (two-step confirm, then HARD)
- **Step 1 — Are you sure?** Names what's irreversible (key out of the vault, saved profile) + the T011 law in plain words: "Unfinished transfers for this bucket that are already on disk will pick back up if you connect the same bucket again — remove them in Transfers first if that's not what you want." Buttons: Cancel / Continue.
- **Step 2 — Type the confirmation word.** "Type the bucket name ***<X>*** to forget it" (bound-bucket-first law; the connection's name when no bucket is bound). Warnings re-listed. Button stays disabled until the typed word matches — then it deletes for real: detach (if attached) → vault delete → row delete.
- Forgetting the selected connection: selection falls back only by explicit user action (boot law untouched).

### Wire inventory (rides T012, nothing new invented)
- list = vault + db `restoreSaved`; connect = `ConnectionHandle.connect` — this call is where the **T004-fold captures ride** (authorize fixture + bad-bucket error, capture-dated); capabilities = `profile()`; attach/detach = `EngineHandle::attach_session` / `detach_session`; forget = detach-if-attached + vault delete + row delete.
- **New app-core seam (only one):** a single `forget_connection` op doing vault + db + detach in one rust call (best-effort order detach → vault → db, loud on partial failure) — never three dart calls racing.

### Implementation laws
- Forget = single rust op, atomic-by-intent; UI never orchestrates cross-store deletes.
- Authorize round-trip captures the T004-fold fixtures at first live run.
- No new vault surface: keyring-only + placeholder (decision 4); D4 banner law stands.
- **FRB SSE-stream law (bitten 2026-12-05):** `RustStreamSink` streams are async* generators over a ReceivePort; a cancelled subscription only completes when the generator resumes on the NEXT event — an idle engine's parked forwarder therefore never finishes a cancel. Engine event-stream cancel is fire-and-forget everywhere (`unawaited(_eventSub?.cancel())`); never `await` it.

### Review checklist — APPROVED (user 2026-12-05, "seems alright" on the mock)
- [x] Row-menu verbs: **Use here / Re-check key / Forget…** as sketched
- [x] Capability-chip explainer wording as sketched
- [x] Step-2 confirmation word: **bucket-name-first, friendly-name fallback** (no veto → law)
- [x] Jargon pass OK as sketched
- **New law from mock review — forget is DEVICE-LOCAL:** the flow never calls B2 key-deletion APIs; Backblaze keeps the key, the device forgets it (the step-2 disclaimer bullet). Restricted keys therefore stay manageable from the UI.

## Goal

Users can add/edit/select/remove B2 connections non-technically (plan §7), including restricted application keys, with degraded-mode honesty.

## Approach

- Add-connection flow: application key + key id entry (or `authorize_account` live validation), friendly name, connection status.
- Support **restricted keys**: surface the key's capabilities (buckets/prefix scope) as read-only info so users know limits without understanding B2 (plan §7: "wherever possible").
- Vault integration per T009 decision (degraded-mode banner when keyring is absent on Linux).
- Non-technical language throughout: no "S3", no "application key" jargon without an explanation line (§1 philosophy).
- Per-connection status + last-used/last-refreshed shown from DB (T006).

## Done-conditions

- [x] Add/edit/delete connection works against a real account (validation round-trip)
- [x] Restricted key with narrower scope connects and its limits are visible in the UI
- [x] Degraded-mode (no keyring) path shows the loud, persistent notice (D4)
- [x] Forget-detach hang root-caused + fixed (2026-12-05 night): idle `watch_engine_events` SSE cancel deadlocked the forget tail (`await _eventSub?.cancel()` never returned after detach, engine parked on `recv().await`); fix = fire-and-forget cancel + loud `vaultBusy` guard on `forgetSaved`; live-detach repro verified fixed on-device (banner paints, row drops, UI unwinds)


- [x] Degraded-vault LIVE proof (2026-12-08, `examples/vault_live.rs`, commit `c190df8`): the
  dbus session connection is process-cached, so keyring-less runs must be FRESH subprocesses
  born on a dead bus. All legs pass — FileVault fallback `store→fetch→delete` round-trips with
  the loud D4 note ("keyring unavailable — using a passphrase-encrypted file vault"), secret
  never plaintext in `credentials.enc`; NullVault refuses with the loose-connection law; a live
  bus boots non-degraded. Closes the T012 "degraded surfacing not live-proven" deferral.

- [x] `vault_status` rerun PASSED (2026-12-08, keyring available+unlocked on the desktop — probe
  answered instantly, no prompt): backend = `keyring`, degraded = `None`, `passphrase_required` = false.
  The S3 keyring-dependent live gate is now unblocked for its next scheduled burst.

- [x] **Keyring LIVE sweep — gate CLOSED (2026-12-09, user present):** ring alive+unlocked; isolated
  `keyring_roundtrip_against_the_default_store` ran for real (0.02 s, no prompt); app-core suite 201
  green ×2 **with the keyring test participating** (run 1 had 1 unnamed contention flake, name lost
  to output capture — runs 2–3 clean per the flake law); bridge 19 · b2-client 51+18 green;
  `vault_live` 4 legs green (classify: fresh healthy process sees keyring=true; file-fallback
  store/fetch/delete; NullVault loud-loose; live bus boots non-degraded). Receipts:
  `var/run/20261209/vault-live/`. The "rides the keyring-unlock rerun" era ends here — every
  carrier is now live-proven on the real store.
