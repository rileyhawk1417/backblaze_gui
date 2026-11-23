# T001 — Workspace & app scaffolding

- **Status:** `in-progress` — scaffolded 2026-11-23 by the agent under the project memory override (backblaze_gui is builder-mode; user reviews at task boundaries). Three of four done-conditions verified on Linux; **Windows leg pending in the user's VM**, and user review of commits `8cc8ca0` + `7e8281e` (superseded in parts by `dafcfb4`, org fix) pending before flipping to `done`.
- **Milestone:** M0 (index: [index.md](../index.md))
- **Depends on:** none

## Approach notes (execution deltas, 2026-11-23)

- Windows build leg **parked 2026-11-23 by user decision** (VM shared-folder setup deferred). Cost: only this checkbox; nothing in T002/T004 depends on it. When un-parked: in the VM, `cd frontend && flutter analyze && flutter build windows`, tick the box, reference commit/SHA.
- `config/` + `scripts/` are **deferred-to-first-consumer**, not dropped: `scripts/` is born at T026 (packaging). `config/` may never exist as files-on-disk — while there is a single edition, capabilities are compile-time Rust constants; a `config/` dir only earns existence if presets become runtime config (T025 decides).

**Unverified:** Windows `flutter analyze` + `flutter build windows` (VM deferred, see above).
- Android applicationId prefix = `dev.seanriley` — **user-decided 2026-11-23**, regenerated in `dafcfb4` (frontend was pure template, so regenerate > file rename). applicationId/namespace: `dev.seanriley.backblaze_gui`.
- Flutter project name `backblaze_gui`, dir `frontend/` (Dart import path `package:backblaze_gui/...`).
- Global commitlint hook (user's `~/dots` config, config-conventional + header ≤ 100) applies to all commits in this repo.

## Goal

A buildable skeleton: Cargo workspace with the crate layout below, plus an empty Flutter desktop app — `cargo test` and `flutter build` run green before any feature work.

## Approach

- Workspace root = repo root: top-level `Cargo.toml` with `[workspace]`, members under `crates/`. Parent level stays clean: `Cargo.toml`, `crates/`, `frontend/`, `config/`, `scripts/`, `docs/`, `plan/`.
- **One repo, not multi-repo** (agreed 2026-11-23): core + bridge + Flutter + Kotlin adapter move in lockstep; cross-repo pinning would recreate the ceremony D1 rejected for the client. `b2-client` extraction remains trigger-based (stable API or second consumer).
- **No desktop/mobile top-level split** (agreed 2026-11-23): one Flutter project targets all three platforms (plan §2 "shared frontend wherever practical"); desktop/mobile differences live in Flutter platform dirs + integration tasks (T022–T024), not in a folder fork.
  - `crates/b2-client` — the B2 Native API client crate. Single crate with internal modules (`auth`, `object`, `multipart`). **Hard hygiene rule from D1:** no app-crate dependencies, no app types in the public API, no references to app concepts (editions, capabilities). Extraction is acknowledged and trigger-based (see plan_review_01 D1).
  - `crates/app-core` — transfer engine, DB, credentials vault, events, connection management, `AppCapabilities` (D6: capabilities plumbing exists from day one).
  - `crates/bridge` — FFI bindings only (populated in T002/T012). DTO-only boundary per plan §13. Bridge depends on `app-core` (never the reverse).
  - `frontend/` — ONE Flutter project for Linux + Windows + Android (`flutter create --platforms linux,windows,android`); the Kotlin service host (T022) will live under `frontend/android/`.
  - `config/` — `AppCapabilities` presets / edition config (D6).
  - `scripts/` — build/package helpers (consumed by T026).
- Toolchain hygiene: `rustfmt`, `clippy` clean-ish, pinned dependency versions, Flutter pinned channel.
- No CI yet (assumption in index); tests run locally.

## Done-conditions

- [x] `cargo build --workspace && cargo test --workspace` green (empty tests acceptable) — cargo 1.99.0; `app-core` 1 test (capabilities Personal preset), fmt + clippy clean
- [ ] `flutter analyze` + Flutter desktop build green on Linux and Windows — **Linux leg green** (analyze: no issues; `flutter build linux --debug` → `build/linux/x64/debug/bundle/backblaze_gui`, Flutter 3.38.6 stable). **Windows leg pending:** run `flutter build windows` in the VM and check the box here
- [x] `b2-client` has zero dependencies on `app-core` or `bridge` (enforced by inspection, `cargo tree`) — `cargo tree -p b2-client` / `-p bridge` list only the crate itself
- [x] `AppCapabilities` struct exists in `app-core` with a default config — `crates/app-core/src/capabilities.rs`, provisional Personal preset, documented as T025-provisional; serde deferred to transport needs (T002)

