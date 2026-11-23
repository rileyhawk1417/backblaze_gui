# T024 — Android kill/resume device test matrix

- **Status:** `not-started`
- **Milestone:** M5 ([index.md](../index.md))
- **Depends on:** [T022](T022-android-service-host.md), [T023](T023-android-mobile-ui.md)

## Goal

The original D2 spike criteria, proven on real hardware: a 1 GB upload survives the realistic kill ladder. This is the wall-clock-heavy, can't-be-compressed part of the plan (index effort guide).

## Approach

Runbook (record results per device in the task file):

1. App backgrounded → OS freeze → resume completes, FGS alive throughout.
2. Activity killed by system (developer options: don't keep activities + real backgrounding) → FGS continues; user returns, UI re-attaches.
3. **Total process death** (task removed from recents / `adb shell am kill`) → service + runtime die → next launch resumes from persisted state (D2 criterion 2).
4. Battery-saver/Doze window with exemption granted vs revoked → behavior documented, loud degradation path exercised (D2.a item 6).
5. OEM battery manager aggressiveness noted (if testing on a vendor ROM) — not fixable, document.
6. Direct-APK sideload install/update flow check (D7 consequence: self-managed updates, T026 dependency preview).

## Done-conditions

- [ ] Criteria from plan_review_01 D2 spike section met verbatim on a real device
- [ ] Runbook results recorded per scenario (pass/fail/notes); failures traced to task-file follow-ups
- [ ] Total-death recovery equal to desktop T011 result (parity check)

