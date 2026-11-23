Backblaze B2 Client

Project Overview & Technical Architecture Brief

Status: Initial architecture proposal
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

Storage SDK

AWS SDK for Rust

S3-compatible operations

B2 API

Backblaze Native API

B2-specific capabilities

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

S3-compatible operations.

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

b2-client/
├── Cargo.toml
│
├── crates/
│   ├── core/
│   ├── storage/
│   ├── provider-b2/
│   ├── provider-s3/
│   ├── transfers/
│   ├── connections/
│   ├── credentials/
│   ├── database/
│   ├── permissions/
│   ├── events/
│   └── previews/
│
├── apps/
│   ├── cli/
│   └── flutter_bridge/
│
├── frontend/
│
├── android/
│
└── config/

The workspace should support independent crate testing and building.

Avoid unnecessary crate fragmentation. Introduce boundaries where they represent meaningful responsibilities.

6. Storage Provider Architecture

Although Backblaze B2 is the initial and primary provider, avoid coupling the entire application to B2-specific structures.

Introduce a storage provider abstraction.

Initial provider implementations:

B2 S3-compatible API.

B2 Native API.

The S3 API should handle ordinary object operations where appropriate.

The Native API should handle B2-specific functionality not available through S3, particularly application key management.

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

Credentials should be stored in secure platform-specific storage rather than plaintext SQLite records.

Support restricted application keys and bucket/prefix-level access wherever possible.

8. Application Editions and Capabilities

The application should be designed for multiple product editions from the beginning.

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

Advanced File Management

View historical versions.

Restore previous versions.

Permanently delete historical versions where authorized.

Preview supported images and documents.

Generate and manage sharing links.

Copy object references and links.

View object metadata.

Manage bucket configuration.

Manage application keys where authorized.

Transfer Management

The transfer engine is a critical component.

Required capabilities:

Concurrent uploads and downloads.

Multipart uploads.

Configurable concurrency.

Progress reporting.

Pause and cancellation where technically supported.

Retry failed operations.

Resume interrupted transfers.

Persist transfer state.

Integrity verification.

Transfer history.

The transfer engine must not depend on the Flutter application remaining active.

Persist sufficient state to recover after application or process termination.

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

Investigate whether flutter_rust_bridge or a small manually maintained C ABI is the better fit.

Avoid exposing internal Rust types directly across the FFI boundary.

Maintain pinned dependencies and reproducible build configurations.

14. Development Milestones

Phase 0: Architecture Validation

Before significant implementation:

Validate Flutter desktop and Android support.

Validate Rust FFI integration.

Test Rust native library builds for all target platforms.

Test secure credential storage.

Verify the selected AWS SDK works against B2.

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

16. Major Risks Requiring Investigation

The implementation team should specifically investigate:

AWS SDK compatibility with Backblaze B2.

Native API versus S3 operation coverage.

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
