# T002 — FFI spike: desktop (FRB v2 streaming progress + boundary panic answer)

- **Status:** `done` **2026-11-29** — all six crossings PASS live on Linux (commits `860b327`, `9201c17`); commit review satisfied by the continuous harness gate reviews. Decision write-up lives in [T003](T003-ffi-spike-android-and-d3-decision.md)
- **Milestone:** M0 ([index.md](../index.md))
- **Depends on:** [T001](T001-workspace-and-app-scaffolding.md) — needs the workspace + bridge crate slot

## Goal

Prove the FFI path works on the Linux desktop with a real streaming-progress wire-up, and answer the boundary-panic question with evidence. This is the desktop half of the D3 spike (decision itself recorded in T003).

## Approach (as executed)

- `flutter_rust_bridge_codegen integrate` v2.13.0 (repo-local at `.tools/bin/`, gitignored) from `frontend/` against `--rust-crate-dir ../crates/bridge` — wired cargokit plugin wrapper (`rust_builder/`), Dart loader (`lib/src/rust/`), and plugin registration in linux/windows `generated_plugins.cmake` (FFI-plugin `bridge`).
- Spike surface `crates/bridge/src/api/boundary_lab.rs` — six crossings, each with a Rust unit test in `#[cfg(test)]`:
  1. `echo_caps(BoundaryCaps) -> BoundaryCaps` — DTO echo mirroring `AppCapabilities` field-for-field (`#[frb(sync)]`)
  2. `next_page_after(Option<i64>) -> ListPage` — collections + Option + nested DTO cursor paging (`#[frb(sync)]`)
  3. `progress_stream(sink: StreamSink<ProgressEvent>, total_ticks, tick_ms)` — OS thread pushes tick events to Dart `Stream`
  4. `fallible_step(should_fail) -> Result<String, LabError>` — typed three-variant error (`Forbidden(String)`, `Throttled { retry_secs }`, `Internal`)
  5. `panic_step()` — deliberate panic behind frb's `catch_unwind`
  6. `create_lab_resource()` / `lab_resource_drop_count()` — `#[frb(opaque)]` handle with `Drop` counting via `AtomicU64`
- Dart probe page `frontend/lib/boundary_lab.dart` — self-driving (`main()` runs probes, prints `[LAB]` lines, `exit(0/1)`) via `--dart-define=RUN_BOUNDARY_LAB=true`, or manual UI page from the shell button.

## Evidence (2026-11-23, Linux host, cargo 1.99.0 / Flutter 3.38.6 / FRB codegen 2.13.0)

`flutter run -d linux --debug --dart-define=RUN_BOUNDARY_LAB=true`:

```
[LAB][0/6] PREP | sync-greet | Hello, Tom!
[LAB][1/6] PASS | echo-dto | roundtrip identical
[LAB][2/6] PASS | cursor-page | first(3 entries, cursor=3) second-first-path=bucket/notes/file-4.txt
[LAB][3/6] PASS | progress-stream | events=10 monotonic=true wall=217ms   (10×20ms ticks, real wall clock)
[LAB][4/6] PASS | typed-error | ok-side=step-ran caught=LabError_Forbidden: LabError.forbidden(field0: lab: access denied by design)
[LAB][5/6] PASS | boundary-panic | caught=PanicException(lab: deliberate boundary panic + full Rust backtrace) | follow-up-call-alive
[LAB][6/6] PASS | resource-drop | disposeOk=true dropCount=1
[LAB] ALL-PASS   (app exit(0))
```

- `cargo test -p bridge` → 5 passed (stream test retired with the StreamSink rewrite); `cargo clippy --workspace` clean; `cargo fmt --check` clean.
- `flutter analyze` → no issues; `flutter test` → 1/1; `flutter build linux --debug` → ✓ (cargokit compiled `libbridge.so` into the bundle).
- **Boundary-panic answer (D2.a item 1, desktop):** frb executes calls inside `catch_unwind`; the panic surfaces in Dart as `PanicException` **carrying the full Rust backtrace**, and a follow-up Rust call succeeds — process alive.

## Friction notes (T003 decision input)

- **Async by default; sync is opt-in `#[frb(sync)]`** — plain fns become Dart `Future` calls.
- **`u32 → int` but `u64 → BigInt` in Dart** (asymmetric unsigned mapping; `totalTicks` int, `tickMs` BigInt). T012 must pick `size_bytes` representation on this basis.
- **Streams are `StreamSink<T>` parameter style in v2.13** — `impl Stream<Item = T>` return signature is NOT supported (codegen: `Unknown ident: Stream`). The D2 thread-ownership shape maps cleanly onto sink-param + OS thread.
- **Rust enums → Dart freezed sealed classes** — requires adding `freezed`/`freezed_annotation`/`build_runner` deps; codegen runs the build_runner step.
- **Codegen silently skips functions that fail generation** (comment left in the .dart file); `stop_on_error: true` added to `flutter_rust_bridge.yaml` to fail loudly.
- **Opaque objects: constructor is async; Dart `dispose()` triggers Rust `Drop`** (counted 1 — exactly-once, no leak).
- First `generate` run auto-installed `cargo expand` (took ~1 min of the run).

## Done-conditions

- [x] Streaming progress visible live in the Flutter app from Rust (10 tick events over real wall clock; see evidence above)
- [x] Panic-at-boundary converts to an error Dart receives (`PanicException` w/ backtrace; no app crash; follow-up call works)
- [x] Evidence recorded in `plan_review_01.md` D3 section + friction notes above; closing item = user commit review

