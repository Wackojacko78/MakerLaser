# Agent instructions for MakerLaser

These rules apply to every AI agent working in this repository, on every task. The current task is
in `agent/TASK.md`; how the workflow fits together is in `agent/README.md`. `agent/TASK.md` defines
the scope of one build, but these rules always apply.

## Start by reading, then report the state

- Read `STATUS.md`, `agent/TASK.md` and the relevant documentation before editing: `README.md`,
  `docs/README.md`, `CONTRIBUTING.md`, `docs/architecture.md`, `SAFETY.md` and `VERIFICATION.md`.
- Inspect the implementation before proposing changes. Never guess at a file you have not read.
- Treat the repository as the source of truth. When the code, tests or documents disagree with the
  task text, this chat or your memory, say so and follow the repository unless the user says
  otherwise.
- Preserve existing user work. Uncommitted changes may be the user's own work and are never yours
  to discard.
- Report the initial branch, commit and working-tree state before editing (for example from
  `git status --short --branch` and `git log -1 --oneline`).

## Git

- **Never discard, reset, stash, clean or overwrite existing changes.**
- Do not commit, push, merge, delete branches or create pull requests unless the user explicitly
  instructs it. The scripts must not do it for you either.
- Do not change branches during a task. `agent-new-task.ps1 -CreateBranch` is the only branch
  action, and only when the user explicitly asks for it.
- Leave the working tree reviewable: no stray binaries, no secrets and no unrelated edits.

## Scope and design

- Keep changes focused on `agent/TASK.md`. If the task is wrong or impossible, stop and explain
  instead of silently widening it.
- Reuse the existing architecture and abstractions; see `docs/architecture.md` and
  `CONTRIBUTING.md`. The UI never builds G-code.
- Do not add dependencies without justification, and never just to avoid writing a small helper.
- Match the surrounding style, naming and file layout.
- Add or update tests for behaviour you change.
- Update `STATUS.md` when architecture, behaviour or the handoff state changes.
- Update `VERIFICATION.md` only with evidence, clearly separating automated verification from
  hardware verification.

## Laser safety (non-negotiable)

- Treat laser motion and laser output as safety-related.
- Never weaken Stop, Alarm, Unlock, authentication, machine-readiness or single-controller-
  connection behaviour. If a change seems to need that, stop and ask.
- Never expose arbitrary G-code control through the phone API.
- New laser-affecting settings default to off, and anything that can make the laser fire needs its
  own limit and warning.
- Never claim hardware validation without real hardware results supplied by the user. A passing
  build or test suite is automated validation, not hardware validation.
- Never mark a hardware test PASS. Only the user records results from the real machine.

## Validation

- Run the canonical validation workflow: `scripts/agent-verify.ps1` in full mode. Quick mode
  (`-Quick`) is for targeted development only and cannot be used for handoff.
- Fix failures introduced by the task. Do not delete, skip or weaken tests to make validation
  pass. If a test is genuinely wrong, explain why and change it honestly.
- Distinguish automated validation (PASS/FAIL from commands) from hardware validation
  (NOT RUN / HARDWARE REQUIRED / PASS only from the user).
- Read `agent/VALIDATION.md` after the run, not just the terminal output.

## Finish the task

- Write the final result to `agent/REPORT.md`, with every section of the template filled in.
- Write the required real-machine tests to `agent/HARDWARE_TEST.md`.
- Run `scripts/agent-status.ps1` and `scripts/agent-finish.ps1`.
- Stop without committing, pushing, merging or changing branches.
