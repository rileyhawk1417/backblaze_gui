# Computer-use overnight — tracking list (PROPOSAL, not law)

- **Status:** TIER B APPROVED (2026-12-07 morning, user: "you are good to run things in B
  tier") — all wired live legs (plan/T016 S2 5.2 GB, T015 end-to-end merged into it,
  T017 real-bucket verification, T013 degraded-vault, T028 slice-1 fixtures) may run under
  the guardrails below, outside the user's working hours, destructive verbs only in
  run-created scratch buckets, keyring passphrase prompt = hard stop.
- **Why overnight:** the UI-testing scheduling law (outside the user's working hours) plus the
  practical unlock — the desktop session (and its keyring) is up, so the real app can attach to
  the vault without anyone typing a passphrase.
- **Hard guardrails regardless of schedule:**
  - Real `app.db` and real buckets get touched on purpose here (that is the point) — but
    DESTRUCTIVE verbs only ever fire against synthetic/dry-run buckets the run creates itself.
  - Everything that can hang follows the timeout law; a hung computer-use step must fail loud
    and move on, never wedge the desktop.
  - Screenshots land in a dated folder (`/tmp/cu-run-<date>/`) and get summarized in
    `/tmp/overnight-b2ui-state.md` — no silent failures.

## Candidates

| # | Item | What computer-use adds | Blockers / risk | Status |
|---|------|------------------------|-----------------|--------|
| 1 | Real-app UI sweep (Connection / Storage / Transfers / Diagnostics) after the T016 UI slices land | Catches what widget tests cannot: real rendering, popover z-order over list rows, dialog layout at small window sizes, theme drift | Needs live connection (keyring via unlocked session); non-destructive walk only | candidate |
| 2 | T016 S1/S2/S3 live-verification leg (~5.2 GB synthetic copy → kill → resume) driven through the real UI instead of the harness | Visual proof the batch rows/resume flow behave on a real bucket; the kill step is a real app/process restart | Large synthetic upload against the real bucket (governed by the ~5.2 GB budget already decided for the wired run) | candidate |
| 3 | T017 real-bucket version-history verification (walk → restore → unhide → perm-delete) | ~~Exercises the destructive T017 confirm flows end-to-end with real B2 round-trips~~ **DONE 2026-12-08 at client level, headless** — `examples/versions_live.rs` round-trips the production seam live (`50ac996`); the UI-driven (computer-use) pass over the real dialogs remains a candidate | Destructive verbs — only inside a run-created scratch bucket, never real data | done-headless (UI pass still candidate) |
| 4 | T013 connection flows live (add → authorize → save → edit → forget two-step) | Confirms the two-step forget dialog and D4 banners under real vault conditions | Vault writes (save/forget a scratch connection the run creates itself) | candidate |
| 5 | T028 recycle-bin UI (once designed slices land) | Same destructive-flow proof pattern for trash moves | none yet — task not built | parked until T028 lands |

## Rules for any run (drafted, not ratified)

1. The run creates its own scratch bucket/connection for anything destructive; it never operates
   on pre-existing user data except read-only browses.
2. Kill/resume experiments may restart the app under test — never other processes (ROG / audio
   stacks stay off-limits per the ops laws).
3. State file (`/tmp/overnight-b2ui-state.md`) gets a per-item section: what ran, screenshots,
   verdicts, anything owed to a morning read.
4. Anything that would need a passphrase typed by hand (keyring unlock prompt actually appearing)
   is a HARD STOP for the run, reported in the morning summary — never guessed or bypassed.
