# Agent-assisted development workflow

- **Status:** COMPLETE
- **Created:** 2026-12-07
- **Branch:** agent-workflow
- **Base commit:** dbc32d8
- **Owner:** user / OpenCode

## Objective

Create a durable, file-based workflow for agent-assisted development in MakerLaser: Copilot writes
the task, OpenCode implements and validates it, and the report, hardware checklist and handoff
state stay in the repository without manual copying.

## Evidence

The repository had `STATUS.md`, `VERIFICATION.md`, `verify-makerlaser.ps1` and `scripts/verify.mjs`,
but no permanent agent instructions and no per-task record. `scripts/verify.mjs` formats the Rust
code (`cargo fmt --all`) and runs `npm install`, so it cannot be the read-only canonical check for
an agent.

## Scope

- New `AGENTS.md` with the permanent agent rules.
- New `agent/` workflow documents and templates.
- New PowerShell scripts in `scripts/` for task creation, validation, status and handoff.
- Self-tests for those scripts.
- Documentation updates in `STATUS.md`, `CONTRIBUTING.md` and `docs/roadmap.md`.
- No product code, no machine-control changes and no new dependencies.

## Requirements

- One file-based cycle: task, implementation, validation, report, hardware checklist, handoff.
- `agent-verify.ps1` discovers and runs the real repository checks, preserves exit codes, writes
  `agent/VALIDATION.md` atomically and keeps raw logs out of Git.
- `agent-finish.ps1` refuses stale validation, incomplete reports and unperformed hardware tests.
- `agent-new-task.ps1` archives the previous cycle instead of destroying it.
- `agent-status.ps1` summarises the state without changing anything.
- Scripts never commit, push, merge, reset, stash or delete branches.
- Phone job progress is added to the backlog only, not implemented.

## Safety requirements

No machine-control behaviour changes. The workflow explicitly keeps hardware validation under
human control: agents may prepare `HARDWARE_TEST.md` but only the user records results, and no
script can mark a hardware test passed. The rules in `SAFETY.md` still apply.

## Exclusions

- No phone job-progress implementation.
- No external service, paid API, daemon, database or agent framework.
- No new runtime dependencies.
- No commits, pushes, merges or branch changes by the scripts (or by this task).

## Acceptance criteria

- [x] `AGENTS.md` carries the permanent rules.
- [x] `agent/` contains TASK, REPORT, HARDWARE_TEST, VALIDATION, HISTORY, README and templates.
- [x] The four scripts exist and are documented.
- [x] Full validation runs through `scripts/agent-verify.ps1`.
- [x] Workflow self-tests pass (`npm run agent:test`).
- [x] `agent-status.ps1` and `agent-finish.ps1` run against the real repository.
- [x] Phone job progress is in `docs/roadmap.md` and not implemented.
- [x] No commit, push, merge or branch change was made.

## Required automated tests

- `scripts/agent-workflow.test.mjs`, run by `npm run agent:test`: root resolution, failing exit
  codes, overall FAIL, stale validation, unsafe overwrite, archive preservation, incomplete
  reports, hardware honesty, quick-mode refusal, Markdown output and destructive-git absence.

## Required hardware tests

None: this task changes only repository scripts and documentation, not machine control or laser
output. The hardware checklist records this as NOT APPLICABLE.

## Relevant files or architecture

- `AGENTS.md` - permanent agent rules.
- `agent/README.md` - the workflow.
- `scripts/agent-common.ps1` - shared helpers (fingerprint, Markdown fields, hardware assessment).
- `scripts/agent-verify.ps1`, `agent-status.ps1`, `agent-new-task.ps1`, `agent-finish.ps1`.
- `scripts/agent-workflow.test.mjs` - the self-tests.
- `package.json` - `agent:test`.
- `STATUS.md`, `CONTRIBUTING.md`, `docs/roadmap.md` - documentation.

## Final reporting

The result is in `agent/REPORT.md`, the machine checklist in `agent/HARDWARE_TEST.md`, and the
validation summary in `agent/VALIDATION.md`. Nothing was committed, pushed, merged or switched.
