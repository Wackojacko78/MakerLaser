# {{TASK_TITLE}}

- **Status:** IN PROGRESS
- **Created:** {{CREATED}}
- **Branch:** {{BRANCH}}
- **Base commit:** {{COMMIT}}
- **Owner:** user / OpenCode

## Objective

<What should exist or work when this task is done, in one or two sentences.>

## Evidence

<User-observed behaviour, screenshots, log lines, failing commands, or "none yet". Keep the raw
detail here; the permanent rules live in AGENTS.md.>

## Scope

<Which parts of the repository may change. Name files or areas when known.>

## Requirements

- <Concrete requirement>
- <Concrete requirement>

## Safety requirements

<Anything that touches laser motion, laser output, Stop, Alarm, Unlock, authentication,
machine readiness or the single controller connection. Otherwise: "No machine-control behaviour
changes. The rules in SAFETY.md still apply.">

## Exclusions

- <What must not change in this task>

## Acceptance criteria

- [ ] <Observable outcome>
- [ ] <Observable outcome>

## Required automated tests

- <Test to add or update. The canonical suite runs in scripts/agent-verify.ps1.>

## Required hardware tests

<Real-machine checks, or "None: this task does not change machine-control or laser behaviour."
Write the checklist to agent/HARDWARE_TEST.md. Only the user records results.>

## Relevant files or architecture

- <Path> - <why>

## Final reporting

Write the result to agent/REPORT.md and the machine checklist to agent/HARDWARE_TEST.md, run
scripts/agent-verify.ps1, then stop without committing, pushing, merging or changing branches.
