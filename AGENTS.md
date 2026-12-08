# AGENTS.md — laws for this repo

This file holds time-stable laws only. It is never a notebook: history and decisions live in memory (`memory search`), working state lives in `plan/CURRENT.md`. A law joins this sheet only after an incident proved it necessary — one line, and the whole sheet stays under ~30 lines.

## Working board
- `plan/CURRENT.md` is the main focus whenever it has content: it states the current target and window, and outranks conversational drift.
- Read CURRENT.md only at state changes, never every turn: session/task start, before a new work batch, after every landing, after any interrupt/hang/restart. Mid-batch, work from what you already hold.
- Empty or stale CURRENT.md → follow the conversation instead.
- Landing ritual: suites green → update the task file → update CURRENT.md → bank state to memory. Land as two commits: code, then plan/docs.

## Shell and process
- Wrap any command that may exceed a minute in `timeout` (e.g. `timeout 600 cargo test ...`) — a hung run must never hang the night.
- After adding tests, never run the full suite blind — run the new tests individually first; fix any hang before the sweep.
- Let builds and test cleanup settle before starting regression suites.
- Capture the PID of anything you launch; manage and kill only by that PID, never by name or pattern. Long work runs detached with strict timeouts.
- A launch command that errors may still have started the process — `ps`-verify before relaunching; duplicate instances are agent-caused, not tolerated.
- Notes and evidence never live in /tmp — repo files or memory only (tmpfs burns on reboot).

## Commits and code
- Local-first: land as commits immediately; pushing is optional and never blocks landing.
- Keep code comments lean — sprawl forces context compaction.
- REDACTED pass on any fixture or artifact carrying credentials, every time, before commit.

## Behavior
- Hard blocker: bank the state, park the task with findings, move to the next — never grind unattended.
- Computer-use/UI-test bursts only outside the user's working hours — explicit user request in-thread is the only carve-out.
- Windows a task launches are closed by that task before it ends (kill strictly by saved PID); POC/preview windows never sit on the user's desktop after the verdict is given.
- Side chats and watchers may read the board, never write it.
