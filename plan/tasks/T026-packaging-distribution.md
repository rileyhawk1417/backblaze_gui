# T026 — Packaging & distribution (direct APK, Windows, Linux)

- **Status:** `not-started`
- **Milestone:** M6 ([index.md](../index.md))
- **Depends on:** [T015](T015-transfer-ux-directory-transfers.md), [T024](T024-android-device-test-matrix.md) — MVP surfaces + device-tested builds

## Goal

Reproducible distributables per D7: direct-APK Android, Windows and Linux desktop packages, self-managed update story.

## Approach

- **Android (D7, decided):** signed release APK (self-signed keystore documented + backed up), direct sideload; **no Play Store**. Self-managed updates: manual reinstall initially; in-app update check is a later option — document the flow for family users ("send them the APK" reality).
- **Windows:** release build + optional installer (installer choice in-task); code signing left optional (paid cert) — document the unsigned-warning tradeoff for family distribution.
- **Linux:** pick deb vs Flatpak vs AppImage in-task (one, not three; Family users get one format); AppImage is the low-ceremony default candidate.
- Pinned toolchains, repeatable build scripts (`scripts/`), versioning scheme.

## Done-conditions

- [ ] All three platform artifacts build reproducibly from clean checkouts
- [ ] Fresh-device install via sideload works (Android) and via package (Linux/Windows)
- [ ] Update story documented for a non-technical recipient per platform

