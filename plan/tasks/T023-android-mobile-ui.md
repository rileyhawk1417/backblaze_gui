# T023 — Android mobile UI (SAF, transfers-first views)

- **Status:** `not-started`
- **Milestone:** M5 ([index.md](../index.md))
- **Depends on:** [T022](T022-android-service-host.md), [T015](T015-transfer-ux-directory-transfers.md)

## Goal

The mobile interface: Android-native file selection (Storage Access Framework), mobile-prioritized screens per plan §10 — photos/videos/documents focus, not desktop admin parity.

## Approach

- Kotlin adapter scope only (plan §4 rule): SAF pickers for upload sources and download targets; no second storage backend in Kotlin.
- Mobile nav: transfers-first, connections, browse (adapting T014 UI); photo-grid preview reusing T021's cache.
- Permissions: storage/media minimums per API 31 baseline; battery-exemption prompt from T022 wired into first-run.
- Persistent-notification progress links to the transfers view.

## Done-conditions

- [ ] Upload photo/video/doc via SAF → transfers visible in the notifications + queue; download to SAF folder works
- [ ] Deep-links from notification to transfer view
- [ ] Plan §10 mobile priority holds: core flows usable one-handed, no desktop-only screens blocking

