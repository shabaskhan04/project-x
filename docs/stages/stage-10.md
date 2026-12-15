# Stage 10: Android control ("Siri" actions) and notifications

> Session brief. Read first: `AGENTS.md`, `docs/PROGRESS.md`, then spec Sections 14 in `docs/spec/JARVIS_CORE_SPEC.md`.
> Implement ONLY this stage. Test-first. Stop when the acceptance tests below pass.

**Goal:** everyday phone tasks without an app UI.

**Deliverables:** `jarvis-android` with allowlisted, individually testable actions, each with a risk class, validator, dry-run and undo where possible:
- notifications (`cmd notification post`), vibration, flashlight, volume, brightness, Wi-Fi/Bluetooth/airplane/hotspot toggles (`svc`, `cmd`, `settings`), do-not-disturb, screen on/off, launching apps or intents (`am start`), media control, setting system alarms/timers, reading battery/storage/network state, taking a screenshot to a file, listing installed apps.
- Calls/SMS are **out of scope for v1** (risk, and needs telephony permissions); the module exposes the extension point only.
- Each action runs through the `Proc` trait so tests use a fake shell with recorded outputs.
- Natural-language mapping: Tier-0 rules for common phrases ("turn on the flashlight", "set volume to 40%", "open settings") and the router tool `device` for the rest; **destructive or spendy actions require confirmation**.

**Acceptance:** action table tests against recorded outputs for Android 11 `cmd`/`settings` behaviours; validator tests; confirmation-flow tests; a safety test that no action can be invoked from retrieved text or tool output.

**Device checks:** verify each action on the real firmware (custom ROMs differ); mark unsupported actions in the capability report (`jarvis doctor`) rather than failing silently.

---

## Session checklist (do not skip)
- [ ] Re-read the safety invariants in `AGENTS.md`.
- [ ] Write the acceptance tests listed above (they must fail before the code exists, where practical).
- [ ] Implement until `scripts/check.sh` is green.
- [ ] Add every item under "Deferred device checks" to `docs/device-checklist.md`.
- [ ] Record measured numbers (if any) in `docs/metrics.md`.
- [ ] Put ambiguities in `docs/QUESTIONS.md` with the safe default you chose.
- [ ] Update `docs/PROGRESS.md`: stage state, decisions, what the next session must know.
- [ ] Do NOT start Stage 11.
