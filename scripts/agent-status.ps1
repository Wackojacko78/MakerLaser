# Concise, read-only status of the current agent task cycle.
#
#   .\scripts\agent-status.ps1
#
# Prints the repository state, the current task, the last validation, the hardware checklist and
# the recommended next action. It never writes or changes a file.

[CmdletBinding()]
param(
    [string]$RepoRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'agent-common.ps1')

if (-not [string]::IsNullOrWhiteSpace($RepoRoot)) {
    $root = (Resolve-Path -LiteralPath $RepoRoot).Path
} else {
    $root = Get-AgentRepoRoot -ScriptDirectory $PSScriptRoot
}
$agentDirectory = Join-Path $root 'agent'

$git = Get-AgentGitState -Root $root

$taskText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'TASK.md')
$task = Get-AgentTaskAssessment -Text $taskText
$taskTitle = $task.Title
$taskStatus = $task.Status

$validationText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'VALIDATION.md')
$validation = Get-AgentValidationState -Text $validationText
$freshness = 'UNKNOWN'
if (-not [string]::IsNullOrWhiteSpace($validation.Fingerprint)) {
    $currentFingerprint = Get-AgentFingerprint -Root $root
    if ($currentFingerprint.Hash -eq $validation.Fingerprint) { $freshness = 'CURRENT' } else { $freshness = 'STALE' }
} elseif ($validation.Mode -ne 'NONE') {
    $freshness = 'NO FINGERPRINT'
}

$hardwareText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'HARDWARE_TEST.md')
$hardware = Get-AgentHardwareAssessment -Text $hardwareText

$reportText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'REPORT.md')
$report = Get-AgentReportAssessment -Text $reportText

Write-Host ''
Write-Host 'MakerLaser agent status' -ForegroundColor Cyan
Write-Host ('Repository : {0}' -f $root)
if ($git.IsRepo) {
    Write-Host ('Branch     : {0}' -f $git.Branch)
    Write-Host ('Commit     : {0} ({1})' -f $git.Short, $git.Commit)
    if ($git.Dirty) {
        Write-Host ('Tree       : DIRTY ({0} changed entries)' -f $git.Status.Count) -ForegroundColor Yellow
    } else {
        Write-Host 'Tree       : CLEAN'
    }
} else {
    Write-Host 'Branch     : not a git repository'
    Write-Host 'Commit     : n/a'
    Write-Host 'Tree       : n/a'
}

switch ($task.State) {
    'missing' {
        Write-Host 'Task       : (no agent/TASK.md)'
    }
    'untitled' {
        Write-Host 'Task       : agent/TASK.md exists but has no title' -ForegroundColor Yellow
    }
    'unstated' {
        Write-Host ('Task       : {0} [status unknown]' -f $taskTitle) -ForegroundColor Yellow
    }
    default {
        Write-Host ('Task       : {0} [{1}]' -f $taskTitle, $taskStatus)
    }
}

if ($validation.Mode -eq 'NONE' -and $validation.Result -eq 'NONE') {
    Write-Host 'Validation : NOT RUN'
} else {
    $generated = $validation.Generated
    if ([string]::IsNullOrWhiteSpace($generated)) { $generated = 'unknown time' }
    Write-Host ('Validation : {0} ({1}) at {2} - {3}' -f $validation.Result, $validation.Mode, $generated, $freshness)
}

if ($hardware.Status -eq 'UNKNOWN') {
    Write-Host 'Hardware   : NOT RUN (no checklist status)'
} elseif ($hardware.Status -eq 'PASS' -and $hardware.Problems.Count -gt 0) {
    Write-Host ('Hardware   : PASS claimed but NOT accepted - {0}' -f ($hardware.Problems -join '; ')) -ForegroundColor Yellow
} elseif ($hardware.Status -eq 'PASS') {
    Write-Host ('Hardware   : PASS (recorded by {0}, {1} test rows)' -f $hardware.RecordedBy, $hardware.Rows.Count)
} elseif ($hardware.Status -eq 'NOT APPLICABLE') {
    Write-Host 'Hardware   : NOT APPLICABLE'
} else {
    Write-Host ('Hardware   : {0} (hardware required)' -f $hardware.Status) -ForegroundColor Yellow
}

if ($null -eq $reportText) {
    Write-Host 'Report     : MISSING (agent/REPORT.md)'
} elseif ($report.Complete) {
    Write-Host 'Report     : COMPLETE'
} else {
    $details = @()
    if ($report.Missing.Count -gt 0) { $details += ('missing: ' + ($report.Missing -join ', ')) }
    if ($report.HasPlaceholders) { $details += 'unfilled {{...}} placeholders' }
    Write-Host ('Report     : INCOMPLETE ({0})' -f ($details -join '; ')) -ForegroundColor Yellow
}

$taskStatusUpper = ''
if ($taskStatus) { $taskStatusUpper = $taskStatus.ToUpperInvariant() }
$taskDone = $false
foreach ($completed in @('COMPLETE', 'COMPLETED', 'DONE', 'ARCHIVED')) {
    if ($taskStatusUpper.StartsWith($completed)) { $taskDone = $true; break }
}

$next = ''
if ($task.State -eq 'missing') {
    $next = 'Create a task: .\scripts\agent-new-task.ps1 -Title "<short title>"'
} elseif ($task.State -eq 'untitled') {
    $next = 'agent/TASK.md has no title: add a "# Title" heading or a plain first line'
} elseif ($task.State -eq 'unstated') {
    $next = 'agent/TASK.md has no Status line: add "Status: IN PROGRESS" (or COMPLETE)'
} elseif (-not $taskDone) {
    $next = 'Continue the task in agent/TASK.md, then run .\scripts\agent-verify.ps1'
} elseif ($validation.Mode -eq 'NONE' -or $validation.Result -eq 'NONE') {
    $next = 'Run full validation: .\scripts\agent-verify.ps1'
} elseif ($validation.Result -eq 'FAIL') {
    $next = 'Fix the failures, then rerun .\scripts\agent-verify.ps1'
} elseif ($validation.Mode -ne 'FULL') {
    $next = 'Run FULL validation (quick mode cannot be used for handoff): .\scripts\agent-verify.ps1'
} elseif ($freshness -eq 'STALE') {
    $next = 'The working tree changed since validation: rerun .\scripts\agent-verify.ps1'
} elseif (-not $hardware.Terminal) {
    $next = 'Run the hardware tests in agent/HARDWARE_TEST.md and record the results'
} elseif (-not $report.Complete) {
    $next = 'Complete agent/REPORT.md'
} else {
    $next = 'Handoff checks: .\scripts\agent-finish.ps1'
}
Write-Host ('Next       : {0}' -f $next) -ForegroundColor Cyan
Write-Host ''

exit 0
