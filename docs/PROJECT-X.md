# Project-X

Project-X is the product name for this repository. The assistant is called **X**.

The repository slug, Rust crate names and CLI commands stay `jarvis` for
compatibility. This is a naming map only. No behaviour changes.

| Product and release docs | Chat, voice and onboarding |
| --- | --- |
| Project-X | X |
| Project-X gateway | X gateway |
| Project-X release candidate | X build |

## What X is

X is a private Life OS for one owner. The rooted Samsung Galaxy A10 is the
primary computer. X saves facts, decisions and reasons in SQLite on the phone.
X keeps unfinished work after a restart. X can call trusted app tools. X
returns a result even when the chat is closed.

The phone owns the memory and the task state. It chooses the route, enforces
permissions and runs app tools. It is not a remote control for a cloud agent.

## Rules by tier

1. Rules answer simple commands: reminders, timers, exact recall, phone
   controls. These paths work offline and need no model.
2. A small local model handles harder local text when it is available.
3. A configured API handles hard reasoning when the phone is online and the
   owner allows it.
4. Work that needs the Internet is queued in SQLite and resumes later.

A model only proposes an action. The A10 validates, authorises, executes,
verifies and records it. Switching models must not change the memory schema,
the approval rules, the tool contracts or the task state.

## Memory rules

- Save locally first. Keep the source reference and the timestamp.
- Keep old versions of a fact. Mark corrections.
- Mark a fact as confirmed or as inference. Mark work as planned or as done.
- Exact and dated records outrank a semantic guess.
- If no recorded source supports an answer, X says so.

## Zero-cost mode

Zero-cost mode is the default. X uses only free entitlements that the owner
configures. X does not upgrade a plan, fall back to a paid service or create
cloud resources. An API key alone does not prove that use is free.

## Status

See [PROGRESS.md](PROGRESS.md) for the implemented, mocked and missing parts.
See [runbook-a10-jan9.md](runbook-a10-jan9.md) for the device test plan.
The A10 is not verified. Only a test on the real phone can mark it verified.
