# T001 — Workspace & app scaffolding

- **Status:** `in-progress` (started 2026-11-23; layout agreed in discussion — see Approach)
- **Milestone:** M0 (index: [index.md](../index.md))
- **Depends on:** none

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

- [ ] `cargo build --workspace && cargo test --workspace` green (empty tests acceptable)
- [ ] `flutter analyze` + Flutter desktop build green on Linux and Windows
- [ ] `b2-client` has zero dependencies on `app-core` or `bridge` (enforced by inspection, `cargo tree`)
- [ ] `AppCapabilities` struct exists in `app-core` with a default config

