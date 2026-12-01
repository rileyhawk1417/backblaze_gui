Backblaze B2 Client

Project Overview & Technical Architecture Brief

Status: Architecture brief v1 — original proposal folded with decisions D1–D7 (T005, 2026-11-29). Where a decided decision contradicts an earlier paragraph in this document, the decision wins.

Implementation status is tracked in plan/index.md (T001–T028) — this document is not re-synced per task.
Project type: Cross-platform B2 file management application
Primary targets: Linux, Windows, Android
Primary objective: Build a user-friendly application for managing Backblaze B2 storage without requiring users to access the Backblaze web dashboard.

1. Project Vision

Build a cross-platform file management application for Backblaze B2.

The application should provide a familiar file-manager experience for managing cloud storage, including:

Browsing buckets, folders and files.

Uploading files and folders.

Downloading files and folders.

Renaming and moving files.

Deleting files and managing historical versions.

Previewing supported file formats.

Searching objects.

Managing multiple storage connections.

Monitoring transfers.

Managing sharing links and storage configuration.

The application is intended for both personal and family use.

The interface must be approachable for non-technical users. Users should not need to understand S3, API keys, object storage or bucket configuration to perform ordinary file operations.

Core philosophy: Backblaze should be the storage provider, not something users have to interact with directly.

2. Platform Targets

Platform

Priority

Technology

Linux

Primary

Flutter

Windows

Primary

Flutter

Android

Primary

Flutter

Android support must include Android 12 (API 31) and newer.

The application should use a shared frontend wherever practical, with platform-specific integrations isolated behind adapters.

3. Proposed Technology Stack

Component

Technology

Responsibility

Application core

Rust

Business logic and orchestration

Desktop/mobile UI

Flutter / Dart

User interface

Rust integration

Dart FFI

Native library communication

Async runtime

Tokio

Concurrent operations

B2 client

In-house Rust crate (`b2-client`)

Backblaze Native API, thin client (D1)

FFI bridge

flutter_rust_bridge 2.13.0 (pinned, D3)

Dart↔Rust bindings

Local database

SQLite

Metadata and application state

Credential storage

OS-native secure storage

API credentials

Android integration

Kotlin

Android-specific lifecycle functionality

Build system

Cargo + Flutter tooling

Compilation and packaging

These are proposed technologies, not all mandatory commitments. Validate compatibility and maintenance status before implementation.

4. Architectural Overview

The application should follow a core-and-adapters architecture.

Rust Core

Rust is responsible for:

Storage provider abstraction.

Backblaze B2 integration.

S3 stays an optional future provider behind the abstraction (D1) — not an initial deliverable.

Connection management.

Bucket and object management.

Upload and download execution.

Multipart transfers.

Transfer recovery.

File integrity verification.

Version management.

Permission and capability enforcement.

Database operations.

Application events.

The Rust core must remain independent of Flutter and Android-specific code.

Flutter Frontend

Flutter is responsible for:

Application navigation.

File browsing interface.

Connection selection.

Upload/download interactions.

Progress visualization.

File previews.

Settings.

Edition-specific presentation.

Flutter must not implement storage-provider logic.

Android Adapter

Kotlin is responsible exclusively for Android-specific functionality, including:

File picker integration where needed.

Background execution.

Foreground services on older Android versions.

User-Initiated Data Transfer Jobs on supported Android versions.

Persistent notifications.

Android lifecycle integration.

Kotlin must not become a second storage or application backend.

CLI (Future)

A standalone Rust CLI is a planned extension.

It should eventually consume the same Rust core and provide scripting and terminal-based file management.

CLI implementation is not part of the initial delivery milestone.

5. Rust Workspace Proposal

Suggested Cargo workspace:

backblaze_gui/                  (one monorepo)
├── Cargo.toml                  (workspace root)
├── crates/
│   ├── b2-client/              pure B2 native-API client — no app types, no DB (D1)
│   ├── app-core/               capabilities + application state; owns the SQLite metadata store
│   ├── bridge/                 FRB surface — depends on app-core, never the reverse
│   └── harness/                scratch live-capture harness + locked fixtures (T004)
├── frontend/                   ONE Flutter project, all three platforms
├── plan/                       task index + per-task files (T001–T028)
└── docs/                       briefs, decisions, API references, behavior contract

The workspace should support independent crate testing and building.

Avoid unnecessary crate fragmentation. Introduce boundaries where they represent meaningful responsibilities.

`b2-client` extraction trigger (D1, written 2026-11-23): extract to its own repo when (a) its API surface is stable across a milestone, or (b) a second consumer exists (CLI, scripts). Dependency hygiene (no app crates, no app types in its public API) is what keeps that extraction a chore instead of a project.

6. Storage Provider Architecture

Although Backblaze B2 is the initial and primary provider, avoid coupling the entire application to B2-specific structures.

Introduce a storage provider abstraction.

Initial provider implementation (D1):

B2 Native API — the only provider during development, via the in-house `b2-client` crate (thin client, personal-use surface, captured fixtures as the behavior contract).

The S3-compatible layer is a deliberate non-goal for now: it collapses from "second provider" to "optional future provider" kept only behind the abstraction in §6. aws-cli / rclone against the same bucket remain the independent verification oracle during development (D1 testing).

Potential future providers should be accommodated without requiring frontend rewrites.

Important B2 semantics

Backblaze B2 is object storage, not a conventional filesystem.

Implementation must account for:

Folder prefixes and object keys.

Rename operations implemented through copy and delete.

Folder moves involving multiple objects.

Object version history.

Hide markers and deletion semantics.

Server-side copying where supported.

Multipart upload behaviour.

Provider-specific operation limitations.

Filename ↔ object-key mapping: deterministic, reversible sanitization with the original key stored in the database; NFC Unicode normalization; Windows-illegal characters handled on download (review 01 minor gap).

Do not pretend every operation is atomic.

For multi-object operations, provide progress reporting, failure handling and recovery.

7. Multi-Connection Management

The application must support multiple independent storage connections.

Example:

Connections
├── Family Storage
│   ├── Bucket A
│   └── Bucket B
│
├── Personal Storage
│   ├── Photos
│   └── Documents
│
└── Additional Storage
    └── Bucket C

Each connection should maintain its own:

Endpoint configuration.

Credentials.

Account identification.

Permissions.

Available buckets.

Connection status.

Local metadata and browsing preferences.

Do not assume one account, one bucket or one application key.

Credentials should be stored in secure platform-specific storage rather than plaintext SQLite records. Linux policy (D4): use the OS keyring when present; otherwise fall back to a passphrase-encrypted file, with the degraded mode surfaced loudly in the UI — never silently weaker. Open sub-decision (settled at Phase 1 credentials work): per-connection secrets vs one master secret.

Support restricted application keys and bucket/prefix-level access wherever possible.

8. Application Editions and Capabilities

Product editions (D6): the Personal/Family split is deferred to Phase 6 — building both now is premature productization. Built from day one instead: the capability plumbing (`AppCapabilities`) so the later split is a configuration flip, not an architectural change.

Initial conceptual editions:

Personal.

Family.

Editions should control available functionality and interface presentation.

Use a capability system rather than scattering build-flavor checks throughout the frontend.

Potential capabilities:

pub struct AppCapabilities {
    pub bucket_management: bool,
    pub key_management: bool,
    pub version_management: bool,
    pub sharing: bool,
    pub advanced_settings: bool,
}

Important distinction:

UI visibility is not security enforcement.

The Rust backend must independently enforce application-level capabilities, while Backblaze credentials enforce actual storage permissions.

Build flavors should select configuration and presentation, not create separate application architectures.

9. Functional Requirements

Essential File Management

Browse buckets and folders.

List files and metadata.

Upload individual files.

Upload directories.

Download individual files.

Download directories.

Rename objects.

Move objects.

Delete objects.

Search objects.

Refresh listings.

Search semantics (D1: B2 has no server-side search — cheapest scope first): (1) filtered scan of the cached folder listing; (2) bucket-wide search over the cached listing; (3) on-demand deep listing with progress. The listing cache and any search index live in the app-core SQLite store (§12) — `b2-client` stays a pure API client and never owns application state, which is what keeps its extraction cheap (D1).

Advanced File Management

View historical versions.

Restore previous versions.

Permanently delete historical versions where authorized.

Preview supported images and documents (thumbnails are a deliberate strategy: B2 has no server-side resizing — thumb cache keyed by file ID + ETag, ranged fetch where useful).

Generate and manage sharing links.

Copy object references and links.

View object metadata.

Show storage usage and quota (b2_get_account_info) — "how full is this" matters to non-technical users.

Manage bucket configuration.

Manage application keys where authorized.

Transfer Management

The transfer engine is a critical component.

Required capabilities:

Concurrent uploads and downloads.

Multipart uploads.

Configurable concurrency — one global Tokio budget partitioned per connection, so a single account cannot starve the others.

Progress reporting.

Pause and cancellation where technically supported.

Retry failed operations (per-API law: 429/503 honored via Retry-After backoff; 401 expired_auth_token triggers auto re-auth and replay of the original request).

Resume interrupted transfers.

Persist transfer state.

Integrity verification.

Transfer history.

Engine independence, made mechanical (D2): the engine must be hostable while no UI engine is alive, and every transfer must be resumable after full process death. Flutter is one client of the engine, not its host. Resume lives in the engine's persisted state — never in a UI session (prior art: Syncthing, research_01_syncthing_android_hosting.md).

10. Android-Specific Requirements

Supported baseline: Android 12 (API 31).

Proposed execution strategy:

Android version

Transfer execution

Android 12/13

Foreground service for long user-initiated transfers

Android 14+

Investigate User-Initiated Data Transfer Jobs

All supported versions

Durable transfer state and recovery

Android integration must handle:

Storage Access Framework.

Document and media selection.

Android permissions.

Persistent notifications.

Background execution restrictions.

Process termination.

Transfer interruption.

Resumption.

Avoid implementing complex Android background infrastructure before validating the basic Rust/Flutter integration.

Android hosting do-not-lose list (D2.a, full version in research_01_syncthing_android_hosting.md): panic containment at the FFI boundary (PROVEN in T002 — Dart receives PanicException, runtime survives); supervisor restart without killing the app process; resume-under-panic (same durable-state invariant verified under both kill models); null-intent engine start on a re-created service instance; orphan cleanup at start; battery-optimization exemption degrading loudly if revoked; Android 14+ FGS types with UIDT jobs as an addition. Supervisor + resume-under-panic are T022 acceptance criteria. Distribution is decided separately (§13, D7).

Mobile functionality should prioritize photos, videos and documents rather than reproducing every advanced desktop administration feature.

11. Desktop Requirements

Linux and Windows are primary desktop targets.

Expected functionality:

Familiar file-manager layout.

Sidebar for connections and buckets.

Breadcrumb navigation.

Grid/list views.

Drag-and-drop uploads.

Context menus.

Multi-selection.

File previews.

Transfer queue.

Search.

Keyboard shortcuts.

Light/dark themes.

The desktop interface should feel like a normal file manager rather than an administrative cloud dashboard.

12. Local Database

SQLite should maintain application metadata.

Potential entities:

Connections.

Buckets.

Cached object listings.

Transfer jobs.

Transfer checkpoints.

Transfer history.

Application preferences.

Recent locations.

Operation history.

The database should not store plaintext credentials.

Remote object state must not be treated as permanently authoritative based on cached metadata.

Implement cache invalidation and remote refresh strategies.

13. Build and Distribution

The project must support reproducible platform-specific builds.

Required build targets:

Linux desktop.

Windows desktop.

Android ARM64 initially.

Additional architectures can be considered later.

Rust libraries must be compiled for the appropriate target ABI.

Flutter communicates with the Rust core through a deliberately designed FFI interface.

FFI bridge is DECIDED (D3, 2026-11-23): flutter_rust_bridge v2, pinned in three places in lockstep — codegen 2.13.0 == Rust crate `flutter_rust_bridge = "=2.13.0"` == pubspec `flutter_rust_bridge: 2.13.0`. Codegen runs repo-local (`.tools/bin`); a machine-global codegen binary is never invoked here. Manual JSON C ABI remains the escape hatch behind the same DTO contract; reassessment criteria live in plan_review_01 (D3). Kotlin→Rust stays JNI + `extern "C"` regardless.

Avoid exposing internal Rust types directly across the FFI boundary.

Maintain pinned dependencies and reproducible build configurations.

Distribution (D7, 2026-11-23): Android ships as a direct-APK sideload — Play Store is out of scope; updates are self-managed (manual reinstall now, in-app update check as a later option). Windows code signing (paid cert) is optional without broad distribution. Linux packaging choice (deb/Flatpak/AppImage) remains open.

14. Development Milestones

Phase 0 is complete (T002/T003 spikes, T004 live capture campaign); T007 (client core) in progress. Per-task status lives in plan/index.md (T001–T028); the phases below are the original shape and are not re-synced.

Phase 0: Architecture Validation

Before significant implementation:

Validate Flutter desktop and Android support.

Validate Rust FFI integration.

Test Rust native library builds for all target platforms.

Test secure credential storage.

Validate the native B2 API surface — auth round-trip, upload/download, large files (done: harness campaign T004; fixtures + docs/contract_b2_behaviour.md).

Investigate Android 12 and Android 14+ background execution.

Deliverable: A working technical proof of concept.

Phase 1: Rust Storage Foundation

Implement:

Workspace structure.

Provider abstraction.

B2 authentication.

Connection management.

Bucket listing.

Object listing.

Basic upload/download.

Error handling.

Deliverable: Functional Rust storage core with automated tests.

Phase 2: Transfer Engine

Implement:

Concurrent transfers.

Multipart uploads.

Cancellation.

Retries.

Durable transfer state.

Recovery.

Integrity verification.

Deliverable: Reliable transfer engine independent of the GUI.

Phase 3: Flutter Integration

Implement:

FFI interface.

Connection selection.

Bucket browsing.

Object listing.

Upload/download interactions.

Transfer progress.

Deliverable: Functional cross-platform file manager prototype.

Phase 4: Full File Management

Implement:

Rename.

Move.

Delete.

Version history.

Search.

Previews.

Sharing links.

Advanced management functionality.

Deliverable: Complete desktop file manager.

Phase 5: Android Integration

Implement:

Native file selection.

Android notifications.

Foreground service compatibility.

UIDT integration where appropriate.

Transfer recovery.

Mobile-specific interface.

Deliverable: Functional Android application.

Phase 6: Product Editions and Distribution

Implement:

Personal/family configurations.

Capability-based interface.

Platform-specific packaging.

Release signing.

Update strategy.

User-facing documentation.

Deliverable: Distributable application editions.

Phase 7: Future CLI

Implement a Rust CLI using the existing core.

Potential functionality:

Connection management.

Bucket listing.

File listing.

Upload/download.

Rename/move/delete.

Version inspection.

JSON output.

This phase is optional and should not delay the graphical applications.

15. Engineering Principles

The implementation should follow these principles:

Rust owns storage and transfer logic.

Flutter owns presentation.

Kotlin is limited to Android-specific integration.

Storage providers are abstracted behind explicit capabilities.

Credentials are never stored in plaintext.

Long-running operations are recoverable.

UI editions are configuration-driven.

Critical operations are independently testable.

Avoid unnecessary dependencies and premature abstractions.

Prefer maintainable, documented implementations over clever shortcuts.

Grow-then-split: grow a module or crate to roughly 300–400 lines / 8–10 methods per domain before splitting; never pre-empt.

Provider errors become stable, user-facing error codes in the core — never bolted onto the UI; localization is a core responsibility for a non-technical audience (the HarnessError taxonomy proven in T004 carries into b2-client).

Panics never cross the FFI boundary silently: caught at the boundary, surfaced as typed errors (T002 proved PanicException + runtime survival); library code bans silent panics.

Defaults obey the same law as capabilities: correctness defaults (part size, retry, re-auth) live in the backend; preference defaults (sort order, view mode) live in the UI. A backend default must never mean "delete something".

16. Major Risks Requiring Investigation

The implementation team should specifically investigate:

Contract drift (D1 testing): a wrong assumption fossilized in day-one fixtures survives every mock-based test — versioning cannot catch it; the opt-in live smoke suite exists for exactly this (plan review 01, testing strategy).

Native-API coverage: does the personal-use surface (~28 calls inventoried 2026-11) cover every product feature? New UI features check the surface before assuming.

Verification checklist status: live answers are recorded in `docs/contract_b2_behaviour.md` (behavior contract — fixture-referenced facts, `TODO(t004)` markers for the unverified remainder). §16's "investigate" items resolve through that doc and the fixture set in `crates/harness/fixtures/`.

Flutter FFI stability and platform build complexity.

Android background transfer lifecycle.

Large-file and multipart recovery.

Version deletion and restoration semantics.

Credential isolation across multiple connections.

Large bucket listing performance.

Desktop and Android filesystem differences.

Cross-platform release automation.

17. Definition of Success

The application is successful when:

A user can connect to multiple B2 accounts.

A user can browse buckets without visiting Backblaze's dashboard.

Uploading and downloading files is straightforward.

Files and folders can be managed through a familiar interface.

Interrupted transfers can recover safely.

Family users can use the application without understanding B2 internals.

Linux, Windows and Android share the same underlying storage implementation.

Personal and family editions can be distributed without maintaining separate codebases.

Final architectural direction: Rust application core + Flutter frontend + minimal platform-specific integrations.

Build the storage engine first. Build the interface around a working engine. Do not let the frontend dictate storage architecture.
