# Implementation report: Agent-assisted development workflow

- **Task:** Agent-assisted development workflow
- **Reported:** 2026-12-07
- **Branch:** agent-workflow
- **Base commit:** dbc32d8
- **Outcome:** COMPLETE (repository automation; hardware not applicable)

## Task

Build a durable, file-based workflow for agent-assisted development: Copilot writes the task,
OpenCode implements it, runs one canonical validation, and writes a structured report and a
hardware-test checklist. The user records real-machine results. No service, daemon, database or
agent framework is added, and nothing may commit, push, merge or change branches. The full
specification is in `agent/TASK.md`.

## Outcome

COMPLETE. All eleven canonical checks passed, including the thirteen workflow self-tests. No
machine-control code changed, so there are no hardware tests; the checklist records NOT APPLICABLE.
Nothing was committed, pushed, merged or switched.

## Repository state before work

- Branch: agent-workflow
- Commit: dbc32d8 (`dbc32d89cfc5bd9cfd44685d61d85c27a66aacfb`)
- Working tree: clean (`git status --porcelain` was empty)
- Existing verification: `verify-makerlaser.ps1` -> `scripts/verify.mjs`, which formats Rust and
  installs npm packages, so it was not suitable as the read-only agent check.

## Architecture findings

- The repository already has `STATUS.md` (handoff state), `VERIFICATION.md` (automated versus
  hardware evidence) and the developer verification helper above.
- There was no permanent agent instruction file (no AGENTS.md or equivalent).
- Rust is a Cargo workspace with six members; the UI is an npm workspace in `apps/desktop-ui`;
  PowerShell is the native Windows shell; CI runs on Ubuntu and Windows.
- `scripts/check-docs.mjs` already enforces documentation consistency, so the agent verifier
  reuses it instead of duplicating those checks.

## Implementation

- `AGENTS.md` holds the permanent rules (read the repo first, preserve user work, no Git actions,
  focused scope, reuse abstractions, laser safety, honest validation, report and hardware files).
- `agent/TASK.md` is the per-task specification; templates keep it short because `AGENTS.md`
  carries the recurring rules.
- `scripts/agent-common.ps1` is shared by all four scripts: repository-root resolution,
  working-tree fingerprint, Markdown field/section parsing, hardware assessment, report-section
  assessment, ANSI stripping and atomic UTF-8 writes.
- `scripts/agent-verify.ps1` discovers the real commands from the repository (Cargo workspace,
  `package.json` scripts, docs checker, git) and runs every one. It records exit codes, durations,
  failure locations and warnings from passing commands, writes `agent/VALIDATION.md` atomically and
  separate raw logs under `agent/logs/<timestamp>/`. Full mode is the default; `-Quick` is a
  documented development subset that handoff refuses.
- `scripts/agent-status.ps1` prints the repository, branch, commit, tree state, task, validation
  freshness, hardware status, report completeness and next action; it writes nothing.
- `scripts/agent-new-task.ps1` archives the previous TASK/REPORT/HARDWARE/VALIDATION documents under
  `agent/history/<timestamp>-<task-name>/`, appends to `agent/HISTORY.md`, clears only generated
  logs, and writes fresh files from the templates. It refuses a non-completed task without
  `-Force`; only explicit `-CreateBranch` creates a branch, and only on a clean tree.
- `scripts/agent-finish.ps1` requires a full PASS whose fingerprint still matches the working
  tree, a complete report, and an honest hardware status. It cross-checks that the report cannot
  claim hardware PASS without user-recorded checklist results, shows the Git state and prints
  suggested commands without running them.
- Phone job progress was added to `docs/roadmap.md` only.

## Files changed

| File | Change |
|---|---|
| `AGENTS.md` | New permanent agent rules |
| `agent/README.md` | New workflow documentation |
| `agent/TASK.md` | New current task (completed bootstrap example) |
| `agent/REPORT.md` | New structured report |
| `agent/HARDWARE_TEST.md` | New hardware checklist (NOT APPLICABLE here) |
| `agent/VALIDATION.md` | Generated validation summary |
| `agent/HISTORY.md` | New task-cycle index |
| `agent/templates/task-template.md` | New task template |
| `agent/templates/report-template.md` | New report template |
| `agent/templates/hardware-test-template.md` | New hardware checklist template |
| `scripts/agent-common.ps1` | New shared helpers |
| `scripts/agent-verify.ps1` | New canonical validation |
| `scripts/agent-status.ps1` | New read-only status summary |
| `scripts/agent-new-task.ps1` | New task-cycle creator |
| `scripts/agent-finish.ps1` | New handoff checks |
| `scripts/agent-workflow.test.mjs` | New self-tests |
| `package.json` | Added `agent:test` |
| `.gitignore` | Ignore `agent/logs/` and atomic-write temp files |
| `STATUS.md` | Handoff entry for this workflow |
| `CONTRIBUTING.md` | Pointer to the agent workflow |
| `docs/roadmap.md` | Backlog entry for phone job progress |

## Tests added or changed

- `scripts/agent-workflow.test.mjs` (13 tests, run by `npm run agent:test`): repository-root
  resolution from another directory, preserved failing exit code, overall FAIL, ANSI-free and
  useful Markdown, stale validation after a file change, unsafe task overwrite refusal, archive
  preservation, dirty-tree branch refusal, incomplete report refusal, hardware PASS without rows,
  `-Force` requiring a reason and never producing a hardware PASS, HARDWARE REQUIRED exit code,
  quick-mode refusal, and the absence of destructive Git commands in the scripts.

## Validation commands and results

| Command | Result |
|---|---|
| `scripts/agent-verify.ps1` (full) | PASS - 11/11 checks, 135.1 s |
| `cargo fmt --all -- --check` | PASS |
| `cargo check --workspace --all-targets --locked` | PASS |
| `cargo test --workspace --no-fail-fast` | PASS - 619 Rust tests |
| `cargo clippy --workspace --all-targets` | PASS (warnings reported, not failures) |
| `npm run ui:typecheck` | PASS |
| `npm run ui:test` | PASS - 68 files, 1402 tests |
| `npm run ui:lint` | PASS |
| `npm run ui:build` | PASS |
| `npm run agent:test` | PASS - 13 tests |
| `node scripts/check-docs.mjs` | PASS - 0 errors, 1 pre-existing warning |
| `git diff --check` | PASS |

Details are in `agent/VALIDATION.md`; raw logs are in `agent/logs/20261207-212559/`.

## Safety review

- Machine control touched: NO
- Stop / Alarm / Unlock / authentication / readiness / single connection weakened: NO
- Laser output or motion affected: NO
- Hardware validation claimed: NO

The workflow keeps hardware validation human: agents may prepare the checklist, only the user
records results, and `agent-finish.ps1` refuses a PASS whose test rows are not PASS and a report
that claims hardware PASS without those results.

## Required hardware tests

None. The checklist is `agent/HARDWARE_TEST.md` and records NOT APPLICABLE because no
machine-control or laser-output code changed.

## Hardware validation status

**NOT APPLICABLE**

## Known limitations

- The scripts were validated on Windows PowerShell 5.1 in this environment. PowerShell 7
  compatibility is by design and code review, not by an actual PowerShell 7 run here.
- CI does not run `agent:test` by itself; the canonical agent validation runs it locally.
- `agent-verify.ps1` discovers the standard Cargo/npm/docs/git checks. A future repository area
  with a different command needs a line in `Get-DiscoveredChecks`.
- The hardware gate trusts the user-edited checklist: a user could write PASS without testing.
  The script can only enforce that the rows and the recorded-by field agree, not that the machine
  was really used.

## Git status

Nothing was committed. At handoff:

```text
 M .gitignore
 M CONTRIBUTING.md
 M STATUS.md
 M docs/roadmap.md
 M package.json
?? AGENTS.md
?? agent/
?? scripts/agent-common.ps1
?? scripts/agent-finish.ps1
?? scripts/agent-new-task.ps1
?? scripts/agent-status.ps1
?? scripts/agent-verify.ps1
?? scripts/agent-workflow.test.mjs
```

`git diff --stat` for tracked files:

```text
 .gitignore      |  5 +++++
 CONTRIBUTING.md |  6 ++++++
 STATUS.md       | 21 +++++++++++++++++++++
 docs/roadmap.md |  4 ++++
 package.json    |  3 ++-
 5 files changed, 38 insertions(+), 1 deletion(-)
```

The untracked files above are not in `git diff --stat`.

## Recommended next step

Review the new files, then commit and push manually after CI is green:

```powershell
.\scripts\agent-verify.ps1
.\scripts\agent-status.ps1
.\scripts\agent-finish.ps1
git add -A
git commit -m "Add agent-assisted development workflow"
git push -u origin HEAD
```
