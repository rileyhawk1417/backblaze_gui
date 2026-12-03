# Building on Windows (T012 slice 4 verifier)

Fresh-clone build guide for the Windows 11 VM (or any Windows box). Windows is the
primary verification platform per the plan (Linux first, Windows second, Android last).
Last verified toolchain assumptions: current stable Rust (MSVC) + current stable Flutter.

## Prerequisites

| Tool | Notes |
| --- | --- |
| **VS 2022 Build Tools** | Workload **"Desktop development with C++"** (MSVC v143 + Windows SDK). Required by BOTH the Rust MSVC toolchain and Flutter's Windows runner. Nothing from VS needs to be opened by hand. |
| **Rust** | `rustup` → default toolchain `stable-x86_64-pc-windows-msvc`. No `rust-toolchain` pin in the repo; current stable is expected (edition 2024). |
| **Flutter** | Windows stable channel with bundled Dart ≥ 3.10.7 (`flutter --version` / `flutter doctor` should show the VS Build Tools and no Windows issues). |
| **git** | Recommended once: `git config --global core.longpaths true` (Windows MAX_PATH bites deep build dirs). |

Everything else is vendored or committed: SQLite compiles from source (`rusqlite bundled`),
the OS keyring uses Windows Credential Manager natively (no extra service), and the 12
flutter_rust_bridge generated files are tracked in git — **a fresh clone needs NO FRB
codegen**. Codegen (`flutter_rust_bridge_codegen generate`, pinned 2.13.0) is only needed
after touching bridge API signatures.

## Clone

```powershell
gh auth login          # once — repo is private; or use an HTTPS PAT
git clone https://github.com/rileyhawk1417/backblaze_gui.git
cd backblaze_gui
```

## Build + run

The bridge crate is a `cdylib` loaded at runtime (not linked into the runner):
`frontend/lib/src/rust/frb_generated.dart` sets `ioDirectory: '../crates/bridge/target/release/'`,
resolved relative to the **current working directory of the running app** (dev-mode law,
proven on Linux). So the debug Flutter app needs the RELEASE cdylib built first:

```powershell
cargo build -p bridge --release      # → crates/bridge/target/release/bridge.dll
cd frontend
flutter pub get
flutter run -d windows               # dev run (hot reload); CWD=frontend makes the DLL resolve
```

Or make a distributable (copy `bridge.dll` next to the exe when launching it standalone):

```powershell
flutter build windows --debug        # → frontend/build/windows/x64/runner/Debug/
```

Windows SmartScreen may block the freshly-built exe on first launch — "More info →
Run anyway".

## Tests / gates (mirror what CI-on-Linux runs)

From repo root:

```powershell
cargo test -p app-core --lib         # 101 green on Linux baseline
cargo test -p bridge --lib           # 16
cargo test -p b2-client              # 43+18 (mock; no creds needed)
cargo clippy --workspace --all-targets   # ZERO warnings is the gate law
cargo fmt --all --check
```

From `frontend/`:

```powershell
flutter analyze
flutter test                         # 23
```

Notes:
- `cargo package` name gotcha: the crate is `app-core`, so `-p app-core` (not `b2gui-app-core`).
- Keyring tests exercise Windows Credential Manager directly and may run in any interactive
  session; on Linux an idle-locked desktop can hang them (known law), Windows unaffected.
- `crates/app-core/examples/transport_live.rs` needs real B2 creds in `.env` — only for
  live-verification runs, never for the gate suite (D7 mock-HTTP law).

## Building from the virtiofs share? Not recommended

Building from a mounted virtiofs share works but is slow (every stat/io crosses the
virtiofsd boundary) and shares the same `target/` across OSes. Prefer cloning inside the
guest; use the share for one-off file drops (e.g. pulling build artifacts back to the host).
