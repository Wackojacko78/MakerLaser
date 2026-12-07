# Hardware test checklist: Agent-assisted development workflow

> **Automated agents must not mark hardware tests as passed.** Only the user records observed
> results on the real machine.

- **Build/task identifier:** Agent-assisted development workflow (bootstrap)
- **Created:** 2026-12-07
- **Commit or working-tree base:** dbc32d8 (agent-workflow), plus uncommitted work
- **Machine:** not used for this task. The current test machine is a Two Trees TTS-55 Pro
  (300 x 300 mm), FluidNC, WebSocket at 192.168.178.39 port 80.
- **Connection:** n/a for this task
- **Controller state at start:** n/a
- **Recorded by:** n/a

## Prerequisites

- [ ] n/a

## Safety setup

- [ ] n/a

## Test cases

| # | Test | Expected result | Observed result | Result | Evidence |
|---|---|---|---|---|---|
| 1 | Repository-only change review | No machine motion, laser output or machine-control code changed | The scripts only read the repository and write local Markdown/log files | NOT APPLICABLE | `git diff --stat` and `agent/REPORT.md` |

## Discovered defects

| # | Test | What happened | Suspected cause | Severity |
|---|---|---|---|---|
| | | | | |

## Retest

| # | Original failure | Fix or commit retested | Result | Evidence |
|---|---|---|---|---|
| | | | NOT RUN | |

## Final hardware-verification status

- **Final hardware-verification status:** NOT APPLICABLE
- **Summary:** This task adds repository scripts and documentation only. No machine-control
  behaviour, laser motion or laser output changed, so there is nothing to test on the machine.
- **Evidence/log references:** automated validation in `agent/VALIDATION.md`
- **Date recorded:** 2026-12-07

Allowed final values: NOT RUN, HARDWARE REQUIRED, PASS, FAIL, NOT APPLICABLE.
`PASS` may only be written by the user after every test case above passed on the real machine.
