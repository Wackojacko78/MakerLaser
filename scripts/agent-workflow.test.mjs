// Tests for the PowerShell agent workflow scripts.
//
//   node --test scripts/agent-workflow.test.mjs
//
// The scripts run against small temporary git repositories, so nothing here touches the real
// repository or the laser. Skipped when PowerShell is not installed (for example a Linux image
// without pwsh).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const repository = path.resolve(scriptsDir, '..');
const SCRIPT_NAMES = ['agent-common.ps1', 'agent-status.ps1', 'agent-verify.ps1', 'agent-new-task.ps1', 'agent-finish.ps1'];

function findPowerShell() {
  for (const shell of ['pwsh', 'powershell']) {
    const probe = spawnSync(shell, ['-NoProfile', '-NonInteractive', '-Command', '$PSVersionTable.PSVersion.ToString()'], {
      encoding: 'utf8',
    });
    if (probe.status === 0) return shell;
  }
  return null;
}

const shell = findPowerShell();
const unavailable = shell ? false : 'PowerShell is not installed';

/** A test that needs PowerShell; skipped (with a reason) when it is not available. */
function workflowTest(name, fn) {
  test(name, shell ? {} : { skip: unavailable }, fn);
}

function runPowerShell(root, script, args = [], options = {}) {
  const invocation = ['-NoProfile', '-NonInteractive'];
  if (process.platform === 'win32') invocation.push('-ExecutionPolicy', 'Bypass');
  invocation.push('-File', path.join(root, 'scripts', script), ...args);
  const result = spawnSync(shell, invocation, {
    cwd: options.cwd ?? root,
    encoding: 'utf8',
    timeout: 180000,
  });
  return { code: result.status, output: (result.stdout ?? '') + (result.stderr ?? '') };
}

function write(root, relative, text) {
  const absolute = path.join(root, relative);
  fs.mkdirSync(path.dirname(absolute), { recursive: true });
  fs.writeFileSync(absolute, text);
}

function read(root, relative) {
  return fs.readFileSync(path.join(root, relative), 'utf8');
}

function git(root, args) {
  const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
  assert.equal(result.status, 0, `git ${args.join(' ')} failed: ${result.stderr}`);
  return (result.stdout ?? '').trim();
}

/** A throwaway git repository with copies of the real workflow scripts and templates. */
function makeRepository(t, files = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'makerlaser-agent-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.mkdirSync(path.join(root, 'scripts'), { recursive: true });
  for (const name of SCRIPT_NAMES) {
    fs.copyFileSync(path.join(repository, 'scripts', name), path.join(root, 'scripts', name));
  }
  fs.cpSync(path.join(repository, 'agent', 'templates'), path.join(root, 'agent', 'templates'), { recursive: true });
  write(root, 'README.md', '# Fixture repository\n');
  write(root, '.gitignore', 'agent/logs/\n');
  for (const [relative, text] of Object.entries(files)) write(root, relative, text);
  git(root, ['init', '-q']);
  git(root, ['config', 'user.email', 'test@example.com']);
  git(root, ['config', 'user.name', 'Test User']);
  git(root, ['add', '-A']);
  git(root, ['commit', '-q', '-m', 'fixture']);
  return root;
}

const REPORT_SECTIONS = [
  'Task',
  'Outcome',
  'Repository state before work',
  'Architecture findings',
  'Implementation',
  'Files changed',
  'Tests added or changed',
  'Validation commands and results',
  'Safety review',
  'Required hardware tests',
  'Hardware validation status',
  'Known limitations',
  'Git status',
  'Recommended next step',
];

function completeReport() {
  return ['# Implementation report', '', ...REPORT_SECTIONS.map((section) => `## ${section}\n\nFixture content.`), ''].join('\n');
}

const HARDWARE_NOT_APPLICABLE = [
  '# Hardware test checklist',
  '',
  '- **Recorded by:** Test User',
  '',
  '- **Final hardware-verification status:** NOT APPLICABLE',
  '',
].join('\n');

const PASSING_PACKAGE = {
  'package.json': JSON.stringify({ scripts: { 'ui:typecheck': 'node pass.mjs' } }, null, 2) + '\n',
  'pass.mjs': 'process.exit(0);\n',
};

workflowTest('agent-status resolves the repository root from another directory', (t) => {
  const elsewhere = fs.mkdtempSync(path.join(os.tmpdir(), 'makerlaser-elsewhere-'));
  t.after(() => fs.rmSync(elsewhere, { recursive: true, force: true }));
  const result = runPowerShell(repository, 'agent-status.ps1', [], { cwd: elsewhere });
  assert.equal(result.code, 0, result.output);
  assert.ok(result.output.includes(`Repository : ${repository}`), result.output);
});

workflowTest('agent-status tells a missing task from one with no title or no status', (t) => {
  const root = makeRepository(t);
  const taskLine = () => {
    const result = runPowerShell(root, 'agent-status.ps1');
    assert.equal(result.code, 0, result.output);
    return result.output.split(/\r?\n/).find((line) => line.trimStart().startsWith('Task ')) ?? '';
  };

  // 1. The file is missing.
  assert.match(taskLine(), /Task\s+: \(no agent\/TASK\.md\)/);

  // 2. The file exists but only has metadata: no title.
  write(root, 'agent/TASK.md', 'Status: IN PROGRESS\n');
  assert.match(taskLine(), /Task\s+: agent\/TASK\.md exists but has no title/);
  assert.doesNotMatch(taskLine(), /no agent\/TASK\.md/);

  // 3. A title, but no status.
  write(root, 'agent/TASK.md', 'SVG colour import and path operation assignment\n');
  assert.match(taskLine(), /Task\s+: SVG colour import and path operation assignment \[status unknown\]/);

  // 4. The structure the current task file really has: a plain title line, then plain fields
  //    (no "#" heading and no "**Status:**" bold).
  write(
    root,
    'agent/TASK.md',
    [
      'SVG colour import and path operation assignment',
      'Status: COMPLETE',
      'Created: 2026-12-07 22:13',
      'Branch: svg-colour-import',
      'Base commit: 1b38127',
      'Owner: user / OpenCode',
      '',
      '## Objective',
      '',
      'Improve the SVG workflow.',
      '',
    ].join('\n'),
  );
  assert.match(taskLine(), /Task\s+: SVG colour import and path operation assignment \[COMPLETE\]/);
});

workflowTest('agent-verify preserves a failing exit code and reports overall FAIL', (t) => {
  const root = makeRepository(t, {
    'package.json': JSON.stringify({ scripts: { 'ui:typecheck': 'node fail.mjs' } }, null, 2) + '\n',
    'fail.mjs': 'process.exit(7);\n',
  });
  const result = runPowerShell(root, 'agent-verify.ps1');
  assert.notEqual(result.code, 0, result.output);
  const markdown = read(root, 'agent/VALIDATION.md');
  assert.match(markdown, /- \*\*Overall result:\*\* \*\*FAIL\*\*/);
  assert.match(markdown, /\| 1 \| `npm run ui:typecheck` \| 7 \|/);
  assert.match(markdown, /## Failures/);
  assert.doesNotMatch(markdown, /\x1B\[/);
});

workflowTest('agent-verify writes a useful, ANSI-free Markdown report', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  const result = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(result.code, 0, result.output);
  const markdown = read(root, 'agent/VALIDATION.md');
  const labels = [
    '# Validation',
    '- **Generated:**',
    '- **Mode:** FULL',
    '- **Branch:**',
    '- **Commit:**',
    '- **Working tree initially clean:**',
    '- **Overall result:** **PASS**',
    '## Commands',
    '## Failures',
    '## Warnings in passing commands',
    '## Git',
    '- `git diff --check`: PASS',
    '`git status --short`',
    '`git diff --stat`',
    '## Logs',
  ];
  for (const label of labels) assert.ok(markdown.includes(label), `missing ${label} in:\n${markdown}`);
  assert.doesNotMatch(markdown, /\x1B\[/);
  const commandsSection = markdown.split('## Commands')[1].split('## Failures')[0];
  const tableRows = commandsSection.split('\n').filter((line) => line.startsWith('|'));
  assert.ok(tableRows.length >= 3, commandsSection);
  const columns = tableRows[0].split('|').length;
  for (const row of tableRows) assert.equal(row.split('|').length, columns, row);
});

workflowTest('a passing validation is detected as stale after a relevant file changes', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  write(root, 'agent/REPORT.md', completeReport());
  write(root, 'agent/HARDWARE_TEST.md', HARDWARE_NOT_APPLICABLE);
  let result = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(result.code, 0, result.output);
  result = runPowerShell(root, 'agent-finish.ps1');
  assert.equal(result.code, 0, result.output);
  fs.appendFileSync(path.join(root, 'pass.mjs'), '\n// changed after validation\n');
  result = runPowerShell(root, 'agent-finish.ps1');
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /STALE/i);
});

workflowTest('agent-new-task refuses to overwrite a non-completed task, then archives it with -Force', (t) => {
  const root = makeRepository(t);
  write(root, 'agent/TASK.md', '# Busy task\n\n- **Status:** IN PROGRESS\n');
  write(root, 'agent/REPORT.md', '# Old report\n\n- **Outcome:** PARTIAL\n\nOLD-REPORT-MARKER\n');
  write(root, 'agent/HARDWARE_TEST.md', '# Old hardware\n\nOLD-HARDWARE-MARKER\n');
  write(root, 'agent/VALIDATION.md', '# Old validation\n\nOLD-VALIDATION-MARKER\n');
  const stateBefore = git(root, ['rev-parse', 'HEAD']) + git(root, ['rev-parse', '--abbrev-ref', 'HEAD']);

  let result = runPowerShell(root, 'agent-new-task.ps1', ['-Title', 'Next task']);
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /not completed/i);
  assert.equal(git(root, ['rev-parse', 'HEAD']) + git(root, ['rev-parse', '--abbrev-ref', 'HEAD']), stateBefore);

  result = runPowerShell(root, 'agent-new-task.ps1', ['-Title', 'Next task', '-Force']);
  assert.equal(result.code, 0, result.output);
  const archived = fs.readdirSync(path.join(root, 'agent', 'history'));
  assert.equal(archived.length, 1);
  const archive = path.join(root, 'agent', 'history', archived[0]);
  assert.match(fs.readFileSync(path.join(archive, 'TASK.md'), 'utf8'), /Busy task/);
  assert.match(fs.readFileSync(path.join(archive, 'REPORT.md'), 'utf8'), /OLD-REPORT-MARKER/);
  assert.match(fs.readFileSync(path.join(archive, 'HARDWARE_TEST.md'), 'utf8'), /OLD-HARDWARE-MARKER/);
  assert.match(fs.readFileSync(path.join(archive, 'VALIDATION.md'), 'utf8'), /OLD-VALIDATION-MARKER/);
  assert.match(read(root, 'agent/TASK.md'), /^# Next task/m);
  assert.match(read(root, 'agent/TASK.md'), /- \*\*Status:\*\* IN PROGRESS/);
  assert.equal(git(root, ['rev-parse', 'HEAD']) + git(root, ['rev-parse', '--abbrev-ref', 'HEAD']), stateBefore);
  assert.equal(git(root, ['stash', 'list']), '');
});

workflowTest('agent-new-task -CreateBranch refuses a dirty working tree', (t) => {
  const root = makeRepository(t);
  write(root, 'agent/TASK.md', '# Done task\n\n- **Status:** COMPLETE\n');
  fs.appendFileSync(path.join(root, 'README.md'), '\nuser work in progress\n');
  const branchBefore = git(root, ['rev-parse', '--abbrev-ref', 'HEAD']);
  const result = runPowerShell(root, 'agent-new-task.ps1', [
    '-Title',
    'Branched task',
    '-BranchName',
    'agent-test-branch',
    '-CreateBranch',
  ]);
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /dirty/i);
  assert.equal(git(root, ['rev-parse', '--abbrev-ref', 'HEAD']), branchBefore);
  assert.equal(fs.existsSync(path.join(root, 'agent', 'history')), false);
});

workflowTest('agent-finish refuses an incomplete report', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  write(root, 'agent/REPORT.md', '# Report\n\n## Task\n\nOnly one section.\n');
  write(root, 'agent/HARDWARE_TEST.md', HARDWARE_NOT_APPLICABLE);
  const verify = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(verify.code, 0, verify.output);
  const result = runPowerShell(root, 'agent-finish.ps1');
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /missing sections/i);
});

workflowTest('agent-finish does not accept PASS when hardware tests were not performed', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  write(root, 'agent/REPORT.md', completeReport());
  write(
    root,
    'agent/HARDWARE_TEST.md',
    [
      '# Hardware test checklist',
      '',
      '- **Recorded by:** Test User',
      '',
      '| # | Test | Expected result | Observed result | Result | Evidence |',
      '|---|---|---|---|---|---|',
      '| 1 | Frame | the outline runs | | NOT RUN | |',
      '',
      '- **Final hardware-verification status:** PASS',
      '',
    ].join('\n'),
  );
  const verify = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(verify.code, 0, verify.output);
  const result = runPowerShell(root, 'agent-finish.ps1');
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /claims PASS/i);
  assert.doesNotMatch(result.output, /Hardware: PASS,/);
});

workflowTest('agent-finish refuses a report that claims hardware PASS without results', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  const report = completeReport().replace(
    '## Hardware validation status\n\nFixture content.',
    '## Hardware validation status\n\nPASS (recorded by the user)',
  );
  write(root, 'agent/REPORT.md', report);
  write(root, 'agent/HARDWARE_TEST.md', '# Hardware test checklist\n\n- **Final hardware-verification status:** NOT RUN\n');
  const verify = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(verify.code, 0, verify.output);
  const result = runPowerShell(root, 'agent-finish.ps1');
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /Never claim hardware validation|no user-recorded PASS/i);
});

workflowTest('agent-finish -Force needs a reason and never turns pending hardware into PASS', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  write(root, 'agent/REPORT.md', completeReport());
  write(root, 'agent/HARDWARE_TEST.md', '# Hardware test checklist\n\n- **Final hardware-verification status:** NOT RUN\n');
  const verify = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(verify.code, 0, verify.output);
  let result = runPowerShell(root, 'agent-finish.ps1', ['-Force']);
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /-Force needs -Reason/i);
  result = runPowerShell(root, 'agent-finish.ps1', ['-Force', '-Reason', 'draft pull request']);
  assert.equal(result.code, 0, result.output);
  assert.match(result.output, /HARDWARE REQUIRED/);
  assert.doesNotMatch(result.output, /Hardware: PASS/);
});

workflowTest('agent-finish reports HARDWARE REQUIRED for an unfinished checklist', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  write(root, 'agent/REPORT.md', completeReport());
  write(root, 'agent/HARDWARE_TEST.md', '# Hardware test checklist\n\n- **Final hardware-verification status:** NOT RUN\n');
  const verify = runPowerShell(root, 'agent-verify.ps1');
  assert.equal(verify.code, 0, verify.output);
  const result = runPowerShell(root, 'agent-finish.ps1');
  assert.equal(result.code, 2, result.output);
  assert.match(result.output, /HARDWARE REQUIRED/);
});

workflowTest('agent-finish refuses quick-mode validation for handoff', (t) => {
  const root = makeRepository(t, PASSING_PACKAGE);
  write(root, 'agent/REPORT.md', completeReport());
  write(root, 'agent/HARDWARE_TEST.md', HARDWARE_NOT_APPLICABLE);
  const quick = runPowerShell(root, 'agent-verify.ps1', ['-Quick']);
  assert.equal(quick.code, 0, quick.output);
  assert.match(read(root, 'agent/VALIDATION.md'), /- \*\*Mode:\*\* QUICK/);
  const result = runPowerShell(root, 'agent-finish.ps1');
  assert.notEqual(result.code, 0, result.output);
  assert.match(result.output, /FULL validation/i);
});

test('the workflow scripts contain no destructive git commands', () => {
  for (const name of SCRIPT_NAMES) {
    const text = fs.readFileSync(path.join(repository, 'scripts', name), 'utf8');
    for (const pattern of [
      /\bgit\s+reset\b/i,
      /\bgit\s+stash\b/i,
      /\bgit\s+clean\b/i,
      /\bgit\s+checkout\b/i,
      /\bgit\s+restore\b/i,
    ]) {
      assert.doesNotMatch(text, pattern, `${name} contains ${pattern}`);
    }
  }
});
