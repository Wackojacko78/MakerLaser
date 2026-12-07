# Hardware test checklist: {{TASK_TITLE}}

> **Automated agents must not mark hardware tests as passed.** Only the user records observed
> results on the real machine. An agent may prepare this checklist, but `PASS` means the user saw
> it pass and wrote it down here.

- **Build/task identifier:** {{TASK_TITLE}}
- **Created:** {{CREATED}}
- **Commit or working-tree base:** {{COMMIT}} ({{BRANCH}})
- **Machine:** Two Trees TTS-55 Pro (300 x 300 mm), GRBL 1.1 / FluidNC
- **Connection:** WebSocket to 192.168.178.39 port 80, or USB serial. This is the current test
  machine example; change it if the setup differs.
- **Controller state at start:** IDLE / ALARM / unknown
- **Recorded by:** <your name>

## Prerequisites

- [ ] The build under test is installed and the version or commit above is correct.
- [ ] The machine is powered, connected, and only MakerLaser owns the connection.
- [ ] Material is scrap, focus is set, and the laser path is clear of people.
- [ ] The physical power switch or emergency stop is within reach.

## Safety setup

- [ ] Eye protection and ventilation are in place.
- [ ] Laser power is the lowest sensible value for the test.
- [ ] STOP has been tried once before any test that moves or fires the laser.

## Test cases

| # | Test | Expected result | Observed result | Result | Evidence |
|---|---|---|---|---|---|
| 1 | <step> | <what should happen> | | NOT RUN | |
| 2 | <step> | <what should happen> | | NOT RUN | |

Allowed Result values: PASS, FAIL, NOT RUN, or BLOCKED with a note.

## Discovered defects

| # | Test | What happened | Suspected cause | Severity |
|---|---|---|---|---|
| | | | | |

## Retest

| # | Original failure | Fix or commit retested | Result | Evidence |
|---|---|---|---|---|
| | | | NOT RUN | |

## Final hardware-verification status

- **Final hardware-verification status:** NOT RUN
- **Summary:** <what passed, what failed, what is still untested>
- **Evidence/log references:** <files, photos, serial output, FluidNC status>
- **Date recorded:** <date>

Allowed final values: NOT RUN, HARDWARE REQUIRED, PASS, FAIL, NOT APPLICABLE.
`PASS` may only be written by the user after every test case above passed on the real machine.
