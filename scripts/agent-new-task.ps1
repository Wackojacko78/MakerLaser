# Starts a new agent task cycle.
#
#   .\scripts\agent-new-task.ps1 -Title "Phone job progress"
#   .\scripts\agent-new-task.ps1 -Title "Phone job progress" -BranchName phone-progress -CreateBranch
#
# The previous TASK/REPORT/HARDWARE_TEST/VALIDATION documents are archived under
# agent/history/<timestamp>-<task-name>/ (never deleted). A non-completed TASK.md needs -Force.
# Branches are never created or switched unless -CreateBranch is passed explicitly, and then
# only on a clean working tree. Generated logs from the previous cycle are cleared.

[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)][string]$Title,
    [string]$BranchName,
    [switch]$CreateBranch,
    [switch]$Force,
    [string]$RepoRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'agent-common.ps1')

function Fail-Task {
    param([Parameter(Mandatory = $true)][string]$Message)
    Write-Host ''
    Write-Host ('REFUSED: ' + $Message) -ForegroundColor Red
    exit 1
}

function Expand-AgentTemplate {
    param(
        [Parameter(Mandatory = $true)][string]$Text,
        [Parameter(Mandatory = $true)][hashtable]$Values
    )
    foreach ($key in $Values.Keys) {
        $Text = $Text.Replace('{{' + $key + '}}', [string]$Values[$key])
    }
    return $Text
}

function Format-HistoryCell {
    param([AllowNull()][string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return '' }
    return ($Text -replace '\r?\n', ' ').Replace('|', '\|').Replace('`', "'").Trim()
}

if (-not [string]::IsNullOrWhiteSpace($RepoRoot)) {
    $root = (Resolve-Path -LiteralPath $RepoRoot).Path
} else {
    $root = Get-AgentRepoRoot -ScriptDirectory $PSScriptRoot
}

$cleanTitle = $Title.Trim()
if ([string]::IsNullOrWhiteSpace($cleanTitle)) { Fail-Task 'The task title is empty.' }

$agentDirectory = Join-Path $root 'agent'
$templateDirectory = Join-Path $agentDirectory 'templates'
$taskTemplatePath = Join-Path $templateDirectory 'task-template.md'
$reportTemplatePath = Join-Path $templateDirectory 'report-template.md'
$hardwareTemplatePath = Join-Path $templateDirectory 'hardware-test-template.md'
foreach ($template in @($taskTemplatePath, $reportTemplatePath, $hardwareTemplatePath)) {
    if (-not (Test-Path -LiteralPath $template -PathType Leaf)) {
        Fail-Task ('Missing template: ' + $template)
    }
}

$documentNames = @('TASK.md', 'REPORT.md', 'HARDWARE_TEST.md', 'VALIDATION.md')
$existingDocuments = @()
foreach ($name in $documentNames) {
    $path = Join-Path $agentDirectory $name
    if (Test-Path -LiteralPath $path -PathType Leaf) { $existingDocuments += $path }
}

$oldTaskText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'TASK.md')
$oldTaskStatus = Get-AgentField -Text $oldTaskText -Name 'Status'
if ($existingDocuments.Count -gt 0 -and -not $Force) {
    $statusUpper = ''
    if ($oldTaskStatus) { $statusUpper = $oldTaskStatus.ToUpperInvariant() }
    $completed = $false
    foreach ($candidate in @('COMPLETE', 'COMPLETED', 'DONE', 'ARCHIVED')) {
        if ($statusUpper.StartsWith($candidate)) { $completed = $true; break }
    }
    if (-not $completed) {
        $shown = $oldTaskStatus
        if ([string]::IsNullOrWhiteSpace($shown)) { $shown = 'missing or unknown' }
        Fail-Task ('agent/TASK.md is not completed (status: {0}). Finish it first, or pass -Force to archive it as superseded. Nothing was changed.' -f $shown)
    }
}

if ($CreateBranch) {
    if ([string]::IsNullOrWhiteSpace($BranchName)) {
        Fail-Task '-CreateBranch needs -BranchName "<name>". Nothing was changed.'
    }
    $gitState = Get-AgentGitState -Root $root
    if (-not $gitState.IsRepo) { Fail-Task '-CreateBranch needs a git repository. Nothing was changed.' }
    if ($gitState.Dirty) {
        Fail-Task 'The working tree is dirty. Commit your own work first (this script never stashes), or omit -CreateBranch. Nothing was changed.'
    }
    $refCheck = Invoke-AgentGitCapture -Root $root -Arguments @('check-ref-format', '--branch', $BranchName)
    if ($refCheck.ExitCode -ne 0) {
        Fail-Task ('"{0}" is not a valid branch name. Nothing was changed.' -f $BranchName)
    }
    $branchExists = Invoke-AgentGitCapture -Root $root -Arguments @('rev-parse', '--verify', '--quiet', ('refs/heads/' + $BranchName))
    if ($branchExists.ExitCode -eq 0) {
        Fail-Task ('Branch "{0}" already exists. Choose another name. Nothing was changed.' -f $BranchName)
    }
    $created = Invoke-AgentGitCapture -Root $root -Arguments @('switch', '-c', $BranchName)
    if ($created.ExitCode -ne 0) {
        Fail-Task ('Could not create branch "{0}": {1}' -f $BranchName, $created.Text.Trim())
    }
    Write-Host ('Created and switched to branch: {0}' -f $BranchName) -ForegroundColor Green
}

$gitState = Get-AgentGitState -Root $root
$branch = 'not a git repository'
$commit = 'n/a'
if ($gitState.IsRepo) {
    $branch = $gitState.Branch
    $commit = $gitState.Short
}
$branchValue = $branch
if (-not [string]::IsNullOrWhiteSpace($BranchName) -and -not $CreateBranch -and $BranchName -ne $branch) {
    $branchValue = $branch + ' (requested: ' + $BranchName + '; not created)'
}

$archiveRelative = $null
if ($existingDocuments.Count -gt 0) {
    $oldTitle = Get-AgentTitle -Text $oldTaskText
    if ([string]::IsNullOrWhiteSpace($oldTitle)) { $oldTitle = 'task' }
    $oldHardwareText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'HARDWARE_TEST.md')
    $oldHardware = Get-AgentHardwareAssessment -Text $oldHardwareText
    $oldReportText = Read-AgentTextFile -Path (Join-Path $agentDirectory 'REPORT.md')
    $oldOutcome = Get-AgentField -Text $oldReportText -Name 'Outcome'
    if ([string]::IsNullOrWhiteSpace($oldOutcome)) { $oldOutcome = $oldTaskStatus }
    if ([string]::IsNullOrWhiteSpace($oldOutcome)) { $oldOutcome = 'UNKNOWN' }

    $historyRoot = Join-Path $agentDirectory 'history'
    if (-not (Test-Path -LiteralPath $historyRoot)) { New-Item -ItemType Directory -Path $historyRoot | Out-Null }
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $safeName = Get-AgentSafeName -Text $oldTitle
    $folderName = $stamp + '-' + $safeName
    $archivePath = Join-Path $historyRoot $folderName
    $suffix = 2
    while (Test-Path -LiteralPath $archivePath) {
        $folderName = $stamp + '-' + $safeName + '-' + $suffix
        $archivePath = Join-Path $historyRoot $folderName
        $suffix++
    }
    New-Item -ItemType Directory -Path $archivePath | Out-Null
    foreach ($document in $existingDocuments) {
        Copy-Item -LiteralPath $document -Destination (Join-Path $archivePath (Split-Path -Leaf $document))
    }
    $archiveRelative = Get-AgentRelativePath -Root $root -Path $archivePath

    $historyPath = Join-Path $agentDirectory 'HISTORY.md'
    $historyText = Read-AgentTextFile -Path $historyPath
    if ([string]::IsNullOrWhiteSpace($historyText)) {
        $historyText = @'
# Task history

A short index of completed task cycles. The full task documents are archived under
`agent/history/<timestamp>-<task-name>/` by `scripts/agent-new-task.ps1`; raw logs are not archived.

| Archived | Task | Outcome | Hardware | Folder |
|---|---|---|---|---|
'@
    }
    if ($historyText -notmatch '(?m)^\|\s*Archived\s*\|') {
        $historyText = $historyText.TrimEnd() + "`n`n| Archived | Task | Outcome | Hardware | Folder |`n|---|---|---|---|---|`n"
    }
    $row = '| {0} | {1} | {2} | {3} | `{4}/` |' -f (Get-Date -Format 'yyyy-MM-dd HH:mm'), (Format-HistoryCell $oldTitle), (Format-HistoryCell $oldOutcome), (Format-HistoryCell $oldHardware.Status), $archiveRelative
    $historyText = $historyText.TrimEnd() + "`n" + $row + "`n"
    Write-AgentTextFileAtomic -Path $historyPath -Text $historyText
    Write-Host ('Archived the previous cycle: {0}/' -f $archiveRelative) -ForegroundColor Green
}

$logsDirectory = Join-Path $agentDirectory 'logs'
$cleared = 0
if (Test-Path -LiteralPath $logsDirectory) {
    foreach ($entry in @(Get-ChildItem -LiteralPath $logsDirectory -Force)) {
        Remove-Item -LiteralPath $entry.FullName -Recurse -Force
        $cleared++
    }
} else {
    New-Item -ItemType Directory -Path $logsDirectory | Out-Null
}
Write-Host ('Cleared generated logs from the previous cycle: {0} entries.' -f $cleared)

$created = Get-Date -Format 'yyyy-MM-dd HH:mm'
$values = @{
    'TASK_TITLE' = $cleanTitle
    'CREATED'    = $created
    'BRANCH'     = $branchValue
    'COMMIT'     = $commit
    'TASK_SLUG'  = (Get-AgentSafeName -Text $cleanTitle)
}

$taskText = Expand-AgentTemplate -Text (Read-AgentTextFile -Path $taskTemplatePath) -Values $values
$reportText = Expand-AgentTemplate -Text (Read-AgentTextFile -Path $reportTemplatePath) -Values $values
$hardwareText = Expand-AgentTemplate -Text (Read-AgentTextFile -Path $hardwareTemplatePath) -Values $values
$validationPlaceholder = Expand-AgentTemplate -Text @'
# Validation

Not run yet for this task.

- **Generated:** {{CREATED}}
- **Mode:** NOT RUN
- **Overall result:** **NOT RUN**

Run `.\scripts\agent-verify.ps1` from any directory to replace this file with a real report.
'@ -Values $values

Write-AgentTextFileAtomic -Path (Join-Path $agentDirectory 'TASK.md') -Text $taskText
Write-AgentTextFileAtomic -Path (Join-Path $agentDirectory 'REPORT.md') -Text $reportText
Write-AgentTextFileAtomic -Path (Join-Path $agentDirectory 'HARDWARE_TEST.md') -Text $hardwareText
Write-AgentTextFileAtomic -Path (Join-Path $agentDirectory 'VALIDATION.md') -Text $validationPlaceholder

Write-Host ''
Write-Host ('New task cycle: {0}' -f $cleanTitle) -ForegroundColor Cyan
Write-Host ('Branch: {0}' -f $branchValue)
Write-Host ('Base commit: {0}' -f $commit)
Write-Host ''
Write-Host 'Next steps:'
Write-Host '  1. Fill in agent/TASK.md (or let Copilot write it).'
Write-Host '  2. In OpenCode, send the short prompt from agent/README.md.'
Write-Host '  3. Run .\scripts\agent-verify.ps1 after the implementation.'
Write-Host '  4. Record real-machine results in agent/HARDWARE_TEST.md yourself, then run .\scripts\agent-finish.ps1.'
Write-Host '  5. Review, commit and push by hand. These scripts never do it.'
Write-Host ''

exit 0
