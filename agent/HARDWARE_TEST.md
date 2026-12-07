# Hardware test checklist: SVG colour import and path operation assignment

> **Automated agents must not mark hardware tests as passed.** Only the user records observed
> results on the real machine. An agent may prepare this checklist, but `PASS` means the user saw
> it pass and wrote it down here.

- **Build/task identifier:** SVG colour import and path operation assignment
- **Created:** 2026-12-07 22:13
- **Commit or working-tree base:** 1b38127 (svg-colour-import)
- **Machine:** Two Trees TTS-55 Pro (300 x 300 mm), GRBL 1.1 / FluidNC
- **Connection:** WebSocket to 192.168.178.39 port 80, or USB serial. This is the current test
  machine example; change it if the setup differs.
- **Controller state at start:** not used (no machine test)
- **Recorded by:** OpenCode (agent): NOT APPLICABLE recorded; no machine result is claimed.

## Prerequisites

Not applicable: no machine test is required for this task.

## Safety setup

Not applicable: no machine test is required for this task.

## Test cases

This build changes SVG import, vector path selection, colour grouping metadata and project
operation assignment only. It does not change machine-control code (connection ownership, Stop,
Alarm, Unlock, framing, laser power validation, phone authentication) and does not change what
the laser does for a given layer. The generated Cut / Score / Fill output still goes through the
existing project, toolpath, G-code and safety pipeline, which is covered by the automated Rust
tests.

| # | Test | Expected result | Observed result | Result | Evidence |
|---|---|---|---|---|---|
| — | No machine test required | The change is desktop-only: import, selection and layer assignment | | NOT APPLICABLE | agent/VALIDATION.md |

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
- **Summary:** This build changes SVG import, vector selection and project operation
  assignment only; it does not change machine-control or laser behaviour, so no real-machine
  test is required. No hardware test was performed or claimed.
- **Evidence/log references:** agent/VALIDATION.md (automated validation only)
- **Date recorded:** 2026-12-07
