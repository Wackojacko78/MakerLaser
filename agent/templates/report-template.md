# Implementation report: {{TASK_TITLE}}

- **Task:** {{TASK_TITLE}}
- **Reported:** {{CREATED}}
- **Branch:** {{BRANCH}}
- **Base commit:** {{COMMIT}}
- **Outcome:** {{OUTCOME}}

## Task

<One paragraph: what was asked. The full specification is in agent/TASK.md.>

## Outcome

<COMPLETE / PARTIAL / BLOCKED, and why. Never claim hardware validation.>

## Repository state before work

- Branch:
- Commit:
- Working tree: clean / dirty (list it)

## Architecture findings

<What the existing code does, which abstractions were reused, and why this shape.>

## Implementation

<What changed and how it works.>

## Files changed

| File | Change |
|---|---|
| <path> | <what changed> |

## Tests added or changed

- <path>: <what it covers>

## Validation commands and results

| Command | Result |
|---|---|
| scripts/agent-verify.ps1 (full) | PASS / FAIL / NOT RUN |

Details are in agent/VALIDATION.md; raw logs are in agent/logs/.

## Safety review

- Machine control touched: YES / NO
- Stop / Alarm / Unlock / authentication / readiness / single connection weakened: NO (explain)
- Laser output or motion affected: YES / NO
- Hardware validation claimed: NO

## Required hardware tests

<None, or the list. The checklist is agent/HARDWARE_TEST.md.>

## Hardware validation status

**NOT RUN** / **HARDWARE REQUIRED** / **PASS (recorded by the user)** / **FAIL** / **NOT APPLICABLE**

## Known limitations

- <Anything not done, not tested, or uncertain>

## Git status

<git status --short and git diff --stat at handoff. Nothing was committed.>

## Recommended next step

<What the user should review or run next.>
