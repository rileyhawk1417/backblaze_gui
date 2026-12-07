# CURRENT — working board

**Target:** **T029 s2 LANDED `0035c0a`** (single-file download dialog + enqueue-time
collision gate; skip-identical = size+sha1 always, <4 MiB sync / ≥ stream) + **s4 polish
LANDED same commit** (relative purge windows, near-deadline restore acknowledge); s1
`4a76765`, T028 s4 `2de4185`. Docs `d80b4ed`+this commit. Suites: flutter **+98** ·
app-core 191 · bridge 18 · b2-client 50 · clippy 0 · fmt clean.
**Running:** big copy tail resume (PID 456182, `phase1-rerun2.pid`, watchdog now 6 h via
`d80b4ed`) — 47/56 slices, ~9 left ≈ 1.5–2.5 h; close-out = byte-exact verify → mark job
complete → archive scratch copy → closes T015 multi-GB e2e (task file gets the note).
**Next (pending user calls):** push decision (origin `2fa8af8`, now ~42 ahead) · T029 s3
(directory planning: per-child collisions, apply-to-all) · s4 = Transfers-view
skipped-children decision.
**Pointers:** `plan/index.md` board · `plan/tasks/T029-download-ux.md` (s1+s2 LANDED) ·
`plan/tasks/T028-recycle-bin.md` (s4 + polish LANDED) · memory:
tier-b-live-legs-2026-12-08, t028-s4 landed note, t029-s1 landed note.
