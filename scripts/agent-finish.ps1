# Handoff checks for an agent task cycle. It never commits, pushes, merges or changes branches.
#
#   .\scripts\agent-finish.ps1
#   .\scripts\agent-finish.ps1 -Force -Reason "opening a draft PR with hardware tests pending"
#
# It requires a FULL agent-verify run that PASSED for the current working tree (a stale PASS is
# refused), a complete agent/REPORT.md, and an honest hardware status. -Force may only bypass the
# "hardware still pending" exit code; it never turns hardware tests into PASS.

[CmdletBinding()]
param(
    [string]$RepoRoot,
    [switch]$Force,
    [string]$Reason
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'agent-common.ps1')

function Fail-Finish {
    param([Parameter(Mandatory = $true)][string]$Message)
    Write-Host ''
    Write-Host ('REFUSED: ' + $Message) -ForegroundColor Red
    exit 1
}

if (-not [string]::IsNullOrWhiteSpace($RepoRoot)) {
    $root = (Resolve-Path -LiteralPath $RepoRoot).Path
} else {
    $root = Get-AgentRepoRoot -ScriptDirectory $PSScriptRoot
}
$agentDirectory = Join-Path $root 'agent'

if ($Force -and [string]::IsNullOrWhiteSpace($Reason)) {
    Fail-Finish '-Force needs -Reason "<why this exception is justified>".'
}

$git = Get-AgentGitState -Root $root
if (-not $git.IsRepo) { Fail-Finish 'This is not a git repository.' }

Write-Host ''
Write-Host 'Handoff checks (nothing will be committed or changed)' -ForegroundColor Cyan
Write-Host ('Repository: {0}' -f $root)
Write-Host ('Branch: {0}  Commit: {1}' -f $git.Branch, $git.Short)
Write-Host ''

$validationText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'VALIDATION.md')
if ([string]::IsNullOrWhiteSpace($validationText)) {
    Fail-Finish 'agent/VALIDATION.md is missing. Run .\scripts\agent-verify.ps1 (full mode) first.'
}
$validation = Get-AgentValidationState -Text $validationText
if ($validation.Mode -ne 'FULL') {
    Fail-Finish ('The last validation was mode "{0}". Handoff needs FULL validation: .\scripts\agent-verify.ps1' -f $validation.Mode)
}
if ($validation.Result -ne 'PASS') {
    Fail-Finish ('The last validation result is "{0}", not PASS. Fix the failures and rerun .\scripts\agent-verify.ps1.' -f $validation.Result)
}
if ([string]::IsNullOrWhiteSpace($validation.Fingerprint)) {
    Fail-Finish 'agent/VALIDATION.md has no working-tree fingerprint (it is old or hand-written). Rerun .\scripts\agent-verify.ps1.'
}

$currentFingerprint = Get-AgentFingerprint -Root $root
if ($currentFingerprint.Hash -ne $validation.Fingerprint) {
    $validatedShort = $validation.Fingerprint.Substring(0, [Math]::Min(12, $validation.Fingerprint.Length))
    $currentShort = $currentFingerprint.Hash.Substring(0, [Math]::Min(12, $currentFingerprint.Hash.Length))
    Fail-Finish ('Validation is STALE: the working tree changed after the PASS run (validated {0}, now {1}). Rerun .\scripts\agent-verify.ps1.' -f $validatedShort, $currentShort)
}
Write-Host 'Validation: PASS (full) for the current working tree.' -ForegroundColor Green

$taskText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'TASK.md')
$taskStatus = Get-AgentField -Text $taskText -Name 'Status'
if ($taskStatus) {
    $taskStatusUpper = $taskStatus.ToUpperInvariant()
    $taskDone = $false
    foreach ($candidate in @('COMPLETE', 'COMPLETED', 'DONE', 'ARCHIVED')) {
        if ($taskStatusUpper.StartsWith($candidate)) { $taskDone = $true; break }
    }
    if (-not $taskDone) {
        Write-Host ('Warning: agent/TASK.md status is "{0}", not COMPLETE.' -f $taskStatus) -ForegroundColor Yellow
    } else {
        Write-Host ('Task: {0}' -f $taskStatus) -ForegroundColor Green
    }
}

$reportText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'REPORT.md')
if ([string]::IsNullOrWhiteSpace($reportText)) {
    Fail-Finish 'agent/REPORT.md is missing. Write the report first.'
}
$report = Get-AgentReportAssessment -Text $reportText
if ($report.Missing.Count -gt 0) {
    Fail-Finish ('agent/REPORT.md is missing sections: {0}' -f ($report.Missing -join ', '))
}
if ($report.HasPlaceholders) {
    Fail-Finish 'agent/REPORT.md still contains {{...}} placeholders. Fill it in.'
}
Write-Host 'Report: all required sections are present.' -ForegroundColor Green

$hardwareText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'HARDWARE_TEST.md')
$hardware = Get-AgentHardwareAssessment -Text $hardwareText

$reportHardware = Get-AgentSectionText -Text $reportText -Name 'Hardware validation status'
if ([string]::IsNullOrWhiteSpace($reportHardware)) {
    $reportHardware = Get-AgentField -Text $reportText -Name 'Hardware validation status'
}
if (-not [string]::IsNullOrWhiteSpace($reportHardware)) {
    $normalizedHardware = $reportHardware.Trim([char[]]@('*', ' ')).ToUpperInvariant()
    if ($normalizedHardware.StartsWith('PASS') -and -not ($hardware.Status -eq 'PASS' -and $hardware.Terminal)) {
        Fail-Finish 'agent/REPORT.md describes hardware validation as PASS, but agent/HARDWARE_TEST.md has no user-recorded PASS results. Never claim hardware validation without real hardware results.'
    }
}

$hardwarePending = $false
if ($hardware.Status -eq 'PASS') {
    if (-not $hardware.Terminal) {
        Fail-Finish ('agent/HARDWARE_TEST.md claims PASS but is not complete: {0}. Only the user may record hardware results.' -f ($hardware.Problems -join '; '))
    }
    Write-Host ('Hardware: PASS, recorded by {0} ({1} test rows).' -f $hardware.RecordedBy, $hardware.Rows.Count) -ForegroundColor Green
} elseif ($hardware.Status -eq 'NOT APPLICABLE') {
    Write-Host 'Hardware: NOT APPLICABLE (recorded in agent/HARDWARE_TEST.md).' -ForegroundColor Green
} else {
    $hardwarePending = $true
    Write-Host ('HARDWARE REQUIRED: hardware status is {0}.' -f $hardware.Status) -ForegroundColor Yellow
    Write-Host 'Run the tests in agent/HARDWARE_TEST.md and record the observed results yourself.' -ForegroundColor Yellow
    Write-Host 'Hardware tests are NOT passed and this script does not mark them.' -ForegroundColor Yellow
    if ($Force) {
        Write-Host 'OVERRIDE (-Force): the hardware gate is bypassed for this handoff.' -ForegroundColor Yellow
        Write-Host ('Reason: {0}' -f $Reason) -ForegroundColor Yellow
        Write-Host 'The hardware status above was not changed.' -ForegroundColor Yellow
    }
}

$diffCheck = Invoke-AgentGitCapture -Root $root -Arguments @('diff', '--check')
if ($diffCheck.ExitCode -ne 0) {
    if (-not [string]::IsNullOrWhiteSpace($diffCheck.Text)) { Write-Host $diffCheck.Text }
    Fail-Finish 'git diff --check found whitespace errors. Fix them before handoff.'
}
Write-Host 'git diff --check: PASS' -ForegroundColor Green

$statusText = (Invoke-AgentGitCapture -Root $root -Arguments @('status', '--short')).Text
$statText = (Invoke-AgentGitCapture -Root $root -Arguments @('diff', '--stat')).Text
Write-Host ''
Write-Host 'git status --short:' -ForegroundColor Cyan
if ([string]::IsNullOrWhiteSpace($statusText)) {
    Write-Host '(clean)'
} else {
    foreach ($line in ($statusText -split "`n")) { Write-Host $line.TrimEnd() }
}
Write-Host ''
Write-Host 'git diff --stat:' -ForegroundColor Cyan
if ([string]::IsNullOrWhiteSpace($statText)) {
    Write-Host '(no tracked changes)'
} else {
    foreach ($line in ($statText -split "`n")) { Write-Host $line.TrimEnd() }
}

$branch = $git.Branch
if ([string]::IsNullOrWhiteSpace($branch) -or $branch -eq 'HEAD') { $branch = '<branch>' }
Write-Host ''
Write-Host 'Suggested Git commands (review first; nothing was executed):' -ForegroundColor Cyan
Write-Host '  git add -A'
Write-Host '  git commit -m "<imperative summary of the change>"'
Write-Host '  git push -u origin HEAD'
Write-Host '  # wait for CI on the pushed branch, then:'
Write-Host ('  git switch main')
Write-Host ('  git pull')
Write-Host ('  git merge {0} --no-edit' -f $branch)
Write-Host ('  git push')
Write-Host ('  git branch -d {0}' -f $branch)
Write-Host ('  git push origin --delete {0}' -f $branch)
Write-Host ('  git fetch --prune')
Write-Host ''

if ($hardwarePending -and -not $Force) {
    Write-Host 'Handoff is NOT complete: real-machine tests are still pending.' -ForegroundColor Yellow
    Write-Host 'Use -Force -Reason "..." only for a documented exception.' -ForegroundColor Yellow
    Write-Host ''
    exit 2
}

Write-Host 'Handoff checks passed.' -ForegroundColor Green
if ($hardwarePending) {
    Write-Host 'Reminder: hardware tests are still pending; the status was not changed.' -ForegroundColor Yellow
}
Write-Host ''

exit 0
