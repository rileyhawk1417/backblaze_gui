# T025 — Capabilities config + Personal/Family edition switch (deferred per D6)

- **Status:** `not-started`
- **Milestone:** M6 ([index.md](../index.md))
- **Depends on:** [T013](T013-connection-management-ux.md) — capability-gated surfaces exist to configure

## Goal

Close out D6: the edition split was **deferred on purpose**; capabilities plumbing has existed since T001, so this task only makes the config real and reviews enforcement.

## Approach

- `AppCapabilities` presets (Personal default; Family sketch) as configuration, not build flavors (plan §8).
- Audit pass: every gated UI element also has backend enforcement (plan §8 rule: UI visibility ≠ security; capability checks live in `app-core`).
- Family differentiators stay parked (multi-connection UX works within one edition — D6); revisit triggers documented.

## Done-conditions

- [ ] Switching capability config changes UI + backend behavior reproducibly
- [ ] Backend-enforcement audit findings recorded (no UI-only gates found)
- [ ] D6 formally closed in `plan_review_01.md` decision log

