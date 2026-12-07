# Canonical agent validation for a MakerLaser task cycle.
#
#   .\scripts\agent-verify.ps1            full validation (the release/handoff default)
#   .\scripts\agent-verify.ps1 -Quick     targeted development checks only
#
# Full mode discovers the repository's real commands (Cargo workspace, package.json scripts,
# docs checker, git whitespace check) and runs every one, even after a failure. It writes a
# summary to agent/VALIDATION.md and timestamped raw output to agent/logs/ (git-ignored).
#
# This deliberately does not wrap scripts/verify.mjs: that developer helper runs `cargo fmt --all`
# (which edits files) and `npm install`. Agent validation must not modify source files or install
# anything.
#
# Exit code: 0 only when every required check passed and the working tree did not change.

[CmdletBinding()]
param(
    [switch]$Quick,
    [string]$RepoRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'agent-common.ps1')

function Get-DiscoveredChecks {
    # Builds the check list from what the repository actually contains, so a different checkout
    # layout is followed instead of assuming this prompt is current.
    param(
        [Parameter(Mandatory = $true)][string]$Root,
        [switch]$QuickMode
    )
    $checks = New-Object System.Collections.Generic.List[object]

    if (Test-Path -LiteralPath (Join-Path $Root 'Cargo.toml')) {
        $checks.Add([pscustomobject]@{ Name = 'Rust format check'; Command = 'cargo'; Arguments = @('fmt', '--all', '--', '--check'); Kind = 'rust-format' })
        $checkArguments = @('check', '--workspace', '--all-targets')
        if (Test-Path -LiteralPath (Join-Path $Root 'Cargo.lock')) { $checkArguments += '--locked' }
        $checks.Add([pscustomobject]@{ Name = 'Rust check'; Command = 'cargo'; Arguments = $checkArguments; Kind = 'rust-check' })
        $checks.Add([pscustomobject]@{ Name = 'Rust tests'; Command = 'cargo'; Arguments = @('test', '--workspace', '--no-fail-fast'); Kind = 'rust-test' })
        $checks.Add([pscustomobject]@{ Name = 'Rust clippy'; Command = 'cargo'; Arguments = @('clippy', '--workspace', '--all-targets'); Kind = 'rust-clippy' })
    }

    $packageJson = Join-Path $Root 'package.json'
    if (Test-Path -LiteralPath $packageJson) {
        try {
            $package = Get-Content -LiteralPath $packageJson -Raw | ConvertFrom-Json
        } catch {
            throw ('package.json is not valid JSON: ' + $_.Exception.Message)
        }
        $scriptNames = @()
        if ($package.PSObject.Properties['scripts']) {
            $scriptNames = @($package.scripts.PSObject.Properties.Name)
        }
        foreach ($name in @('ui:typecheck', 'ui:test', 'ui:lint', 'ui:build', 'agent:test')) {
            if ($scriptNames -contains $name) {
                $checks.Add([pscustomobject]@{
                    Name      = 'npm run ' + $name
                    Command   = 'npm'
                    Arguments = @('run', $name)
                    Kind      = 'npm-' + ($name -replace ':', '-')
                })
            }
        }
    }

    if (Test-Path -LiteralPath (Join-Path $Root 'scripts/check-docs.mjs')) {
        $checks.Add([pscustomobject]@{ Name = 'Documentation check'; Command = 'node'; Arguments = @('scripts/check-docs.mjs'); Kind = 'docs' })
    }

    $gitState = Get-AgentGitState -Root $Root
    if ($gitState.IsRepo) {
        $checks.Add([pscustomobject]@{ Name = 'Git whitespace check'; Command = 'git'; Arguments = @('diff', '--check'); Kind = 'git-diff-check' })
    }

    if ($QuickMode) {
        $quickKinds = @('rust-format', 'rust-check', 'npm-ui-typecheck', 'docs', 'git-diff-check')
        $checks = @($checks | Where-Object { $quickKinds -contains $_.Kind })
    }
    return $checks
}

function Get-FailureLocation {
    # The first useful error line in a raw log, shortened and made safe for Markdown.
    param([Parameter(Mandatory = $true)][string]$LogPath)
    if (-not (Test-Path -LiteralPath $LogPath)) { return 'no log was written' }
    $patterns = @(
        '^\s*error(\[|:|\s)',
        '^\s*ERROR\b',
        'error TS\d+',
        '^\s*FAIL\b',
        '^\s*--- FAIL',
        'npm ERR!',
        'AssertionError',
        'thread .* panicked',
        '^\s*failed\b'
    )
    $lines = @(Get-Content -LiteralPath $LogPath -ErrorAction SilentlyContinue)
    foreach ($line in $lines) {
        $clean = (Remove-AgentAnsi -Text $line).Trim()
        foreach ($pattern in $patterns) {
            if ($clean -match $pattern) {
                if ($clean.Length -gt 220) { $clean = $clean.Substring(0, 220) + '...' }
                $clean = $clean.Replace('|', '\|').Replace('`', "'")
                return $clean
            }
        }
    }
    return 'see the raw log for the first error'
}

function Get-WarningLines {
    # Warnings in a command that still passed. They are reported, never turned into a failure
    # unless the command itself returned one.
    param(
        [Parameter(Mandatory = $true)][string]$LogPath,
        [int]$Limit = 3
    )
    $warnings = @()
    if (-not (Test-Path -LiteralPath $LogPath)) { return $warnings }
    foreach ($line in @(Get-Content -LiteralPath $LogPath -ErrorAction SilentlyContinue)) {
        $clean = (Remove-AgentAnsi -Text $line).Trim()
        if ($clean -match '^\+\s*(CategoryInfo|FullyQualifiedErrorId)\b') { continue }
        if ($clean -match '^At line:\d+ char:\d+') { continue }
        $clean = $clean -replace '^[A-Za-z0-9_.-]+\.exe\s+:\s+', ''
        if ($clean -match '(?i)\bwarning\b') {
            if ($clean.Length -gt 200) { $clean = $clean.Substring(0, 200) + '...' }
            $warnings += $clean.Replace('|', '\|').Replace('`', "'")
            if ($warnings.Count -ge $Limit) { break }
        }
    }
    return $warnings
}

function Invoke-AgentCheck {
    # Runs one command, keeps its real exit code, and writes its full output to its own log.
    param(
        [Parameter(Mandatory = $true)]$Check,
        [Parameter(Mandatory = $true)][string]$LogDirectory,
        [Parameter(Mandatory = $true)][int]$Index,
        [Parameter(Mandatory = $true)][string]$Root
    )
    $slug = Get-AgentSafeName -Text $Check.Name -MaxLength 40
    $logName = ('{0:d2}-{1}.log' -f $Index, $slug)
    $logPath = Join-Path $LogDirectory $logName
    $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    $exitCode = 0
    $commandArguments = @($Check.Arguments)

    $previous = $ErrorActionPreference
    Push-Location -LiteralPath $Root
    try {
        $ErrorActionPreference = 'Continue'
        & $Check.Command @commandArguments 2>&1 | Out-File -LiteralPath $logPath -Encoding utf8
        $exitCode = $LASTEXITCODE
        if ($null -eq $exitCode) { $exitCode = 0 }
    } catch {
        ($_ | Out-String) | Out-File -LiteralPath $logPath -Encoding utf8 -Append
        $exitCode = 127
    } finally {
        $ErrorActionPreference = $previous
        Pop-Location
        $stopwatch.Stop()
    }

    $failure = ''
    $warnings = @()
    if ($exitCode -ne 0) {
        $failure = Get-FailureLocation -LogPath $logPath
    } else {
        $warnings = @(Get-WarningLines -LogPath $logPath)
    }
    return [pscustomobject]@{
        Index       = $Index
        Name        = $Check.Name
        Kind        = $Check.Kind
        Command     = $Check.Command
        Arguments   = $commandArguments
        ExitCode    = $exitCode
        Seconds     = $stopwatch.Elapsed.TotalSeconds
        LogPath     = $logPath
        LogRelative = Get-AgentRelativePath -Root $Root -Path $logPath
        Failure     = $failure
        Warnings    = $warnings
    }
}

function Get-CleanGitDisplayText {
    # Drops git's line-ending advisories from the displayed status/diff summary. They are not
    # part of the repository state and only add noise to the handoff.
    param([AllowNull()][string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return '' }
    $lines = @($Text -split "`n" | Where-Object {
        $line = $_.TrimEnd()
        $line -notmatch '^warning: in the working copy of ' -and $line -notmatch '^warning: CRLF will be replaced'
    })
    return ($lines -join "`n")
}

function New-ValidationMarkdown {
    param(
        [Parameter(Mandatory = $true)][string]$Mode,
        [Parameter(Mandatory = $true)][string]$Overall,
        [Parameter(Mandatory = $true)][datetime]$StartedAt,
        [Parameter(Mandatory = $true)]$GitBefore,
        [Parameter(Mandatory = $true)]$Fingerprint,
        [Parameter(Mandatory = $true)][object[]]$Results,
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$GitStatusText,
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$GitDiffStatText,
        [Parameter(Mandatory = $true)][string]$LogDirectoryRelative,
        [Parameter(Mandatory = $true)][double]$TotalSeconds
    )
    $invariant = [System.Globalization.CultureInfo]::InvariantCulture
    $generated = $StartedAt.ToString('yyyy-MM-dd HH:mm:ss zzz', $invariant)
    $generatedIso = $StartedAt.ToString('o', $invariant)

    $md = New-Object System.Collections.Generic.List[string]
    $md.Add('# Validation')
    $md.Add('')
    $md.Add('Generated by `scripts/agent-verify.ps1`. Do not edit by hand: rerun the script.')
    $md.Add('')
    $md.Add('<!-- agent-validation')
    $md.Add('mode: ' + $Mode)
    $md.Add('result: ' + $Overall)
    $md.Add('fingerprint: ' + $Fingerprint.Hash)
    $md.Add('head: ' + $Fingerprint.Head)
    $md.Add('branch: ' + $Fingerprint.Branch)
    $md.Add('generated: ' + $generatedIso)
    $md.Add('-->')
    $md.Add('')
    $md.Add(('- **Generated:** {0}' -f $generated))
    $md.Add(('- **Mode:** {0}' -f $Mode))
    if ($Mode -eq 'QUICK') {
        $md.Add('  (Targeted development checks only. This cannot be used for handoff.)')
    }

    if ($GitBefore.IsRepo) {
        $md.Add(('- **Branch:** `{0}`' -f $GitBefore.Branch))
        $md.Add(('- **Commit:** `{0}` ({1})' -f $GitBefore.Short, $GitBefore.Commit))
    } else {
        $md.Add('- **Branch:** not a git repository')
        $md.Add('- **Commit:** n/a')
    }
    if ($GitBefore.IsRepo) {
        if ($GitBefore.Dirty) {
            $md.Add(('- **Working tree initially clean:** NO ({0} changed entries)' -f $GitBefore.Status.Count))
        } else {
            $md.Add('- **Working tree initially clean:** YES')
        }
        $treeSummary = 'CLEAN'
        if ($GitBefore.Dirty) { $treeSummary = 'DIRTY (' + $GitBefore.Status.Count + ' entries)' }
        $md.Add(('- **Working tree at start:** {0}' -f $treeSummary))
    } else {
        $md.Add('- **Working tree initially clean:** n/a')
    }
    $md.Add(('- **Working-tree fingerprint:** `{0}`' -f $Fingerprint.Hash))
    $md.Add(('- **Overall result:** **{0}**' -f $Overall))
    $md.Add(('- **Duration:** {0}' -f (Format-AgentDuration $TotalSeconds)))
    $md.Add('')

    $md.Add('## Commands')
    $md.Add('')
    $md.Add('| # | Command | Exit code | Duration | Result |')
    $md.Add('|---|---|---|---|---|')
    foreach ($result in $Results) {
        $command = (($result.Command + ' ' + ($result.Arguments -join ' '))).Trim()
        if ([string]::IsNullOrWhiteSpace($command)) { $command = $result.Name }
        $command = $command.Replace('|', '\|').Replace('`', "'")
        $verdict = 'PASS'
        if ($result.ExitCode -ne 0) { $verdict = 'FAIL' }
        $md.Add(('| {0} | `{1}` | {2} | {3} | {4} |' -f $result.Index, $command, $result.ExitCode, (Format-AgentDuration $result.Seconds), $verdict))
    }
    $md.Add('')

    $md.Add('## Failures')
    $md.Add('')
    $failed = @($Results | Where-Object { $_.ExitCode -ne 0 })
    if ($failed.Count -eq 0) {
        $md.Add('None.')
    } else {
        foreach ($result in $failed) {
            $command = (($result.Command + ' ' + ($result.Arguments -join ' '))).Trim()
            if ([string]::IsNullOrWhiteSpace($command)) { $command = $result.Name }
            $command = $command.Replace('|', '\|').Replace('`', "'")
            $md.Add(('- **#{0} `{1}`** - exit code {2}' -f $result.Index, $command, $result.ExitCode))
            $md.Add(('  - {0}' -f $result.Failure))
            if (-not [string]::IsNullOrWhiteSpace($result.LogRelative)) {
                $md.Add(('  - Log: `{0}`' -f $result.LogRelative))
            }
        }
    }
    $md.Add('')

    $md.Add('## Warnings in passing commands')
    $md.Add('')
    $warningLines = @()
    foreach ($result in @($Results | Where-Object { $_.ExitCode -eq 0 })) {
        foreach ($warning in $result.Warnings) {
            if ($warningLines -notcontains $warning) { $warningLines += $warning }
        }
    }
    if ($warningLines.Count -eq 0) {
        $md.Add('None.')
    } else {
        foreach ($warning in $warningLines) { $md.Add('- ' + $warning) }
        $md.Add('')
        $md.Add('Warnings do not fail a command unless the repository treats them as errors.')
    }
    $md.Add('')

    $md.Add('## Git')
    $md.Add('')
    $gitCheck = $Results | Where-Object { $_.Kind -eq 'git-diff-check' } | Select-Object -First 1
    if ($gitCheck) {
        $gitVerdict = 'PASS'
        if ($gitCheck.ExitCode -ne 0) { $gitVerdict = 'FAIL' }
        $md.Add(('- `git diff --check`: {0} (exit {1})' -f $gitVerdict, $gitCheck.ExitCode))
    } else {
        $md.Add('- `git diff --check`: not run (not a git repository)')
    }
    $md.Add('')
    $md.Add('`git status --short`:')
    $md.Add('')
    $md.Add('~~~text')
    $cleanStatus = Get-CleanGitDisplayText -Text $GitStatusText
    if ([string]::IsNullOrWhiteSpace($cleanStatus)) {
        $md.Add('(clean)')
    } else {
        foreach ($line in ($cleanStatus -split "`n")) { $md.Add($line.TrimEnd()) }
    }
    $md.Add('~~~')
    $md.Add('')
    $md.Add('`git diff --stat`:')
    $md.Add('')
    $md.Add('~~~text')
    $cleanStat = Get-CleanGitDisplayText -Text $GitDiffStatText
    if ([string]::IsNullOrWhiteSpace($cleanStat)) {
        $md.Add('(no tracked changes)')
    } else {
        foreach ($line in ($cleanStat -split "`n")) { $md.Add($line.TrimEnd()) }
    }
    $md.Add('~~~')
    $md.Add('')

    $md.Add('## Logs')
    $md.Add('')
    $md.Add(('- Raw output: `{0}/` (git-ignored; not part of the handoff).' -f $LogDirectoryRelative))
    $md.Add('')
    return (($md -join "`n") + "`n")
}

# --- main -------------------------------------------------------------------------------------

if (-not [string]::IsNullOrWhiteSpace($RepoRoot)) {
    $root = (Resolve-Path -LiteralPath $RepoRoot).Path
} else {
    $root = Get-AgentRepoRoot -ScriptDirectory $PSScriptRoot
}

$agentDirectory = Join-Path $root 'agent'
$logsRoot = Join-Path $agentDirectory 'logs'
if (-not (Test-Path -LiteralPath $agentDirectory)) { New-Item -ItemType Directory -Path $agentDirectory | Out-Null }
if (-not (Test-Path -LiteralPath $logsRoot)) { New-Item -ItemType Directory -Path $logsRoot | Out-Null }

$runStamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$logDirectory = Join-Path $logsRoot $runStamp
$suffix = 2
while (Test-Path -LiteralPath $logDirectory) {
    $logDirectory = Join-Path $logsRoot ($runStamp + '-' + $suffix)
    $suffix++
}
New-Item -ItemType Directory -Path $logDirectory | Out-Null
$logDirectoryRelative = Get-AgentRelativePath -Root $root -Path $logDirectory

$env:CARGO_TERM_COLOR = 'never'
$env:NO_COLOR = '1'
$env:FORCE_COLOR = '0'

$mode = 'FULL'
if ($Quick) { $mode = 'QUICK' }

$startedAt = Get-Date
$totalStopwatch = [System.Diagnostics.Stopwatch]::StartNew()
$gitBefore = Get-AgentGitState -Root $root
$fingerprintBefore = Get-AgentFingerprint -Root $root

Write-Host ''
Write-Host ('MakerLaser agent validation ({0} mode)' -f $mode) -ForegroundColor Cyan
Write-Host ('Repository: {0}' -f $root)
if ($gitBefore.IsRepo) {
    Write-Host ('Branch: {0}  Commit: {1}' -f $gitBefore.Branch, $gitBefore.Short)
} else {
    Write-Host 'Not a git repository.'
}
Write-Host ''

$checks = @(Get-DiscoveredChecks -Root $root -QuickMode:$Quick)
$results = @()
if ($checks.Count -eq 0) {
    Write-Host 'No validation checks were discovered.' -ForegroundColor Red
    $results += [pscustomobject]@{
        Index       = 1
        Name        = 'No validation checks discovered'
        Kind        = 'discovery'
        Command     = ''
        Arguments   = @()
        ExitCode    = 127
        Seconds     = 0.0
        LogPath     = ''
        LogRelative = ''
        Failure     = 'No Cargo.toml, package.json scripts, docs checker or git repository was found.'
        Warnings    = @()
    }
} else {
    $index = 0
    foreach ($check in $checks) {
        $index++
        Write-Host -NoNewline (('[ {0}/{1} ] {2} ... ' -f $index, $checks.Count, $check.Name))
        $result = Invoke-AgentCheck -Check $check -LogDirectory $logDirectory -Index $index -Root $root
        $results += $result
        if ($result.ExitCode -eq 0) {
            Write-Host ('PASS ({0})' -f (Format-AgentDuration $result.Seconds)) -ForegroundColor Green
        } else {
            Write-Host ('FAIL (exit {0}, {1})' -f $result.ExitCode, (Format-AgentDuration $result.Seconds)) -ForegroundColor Red
        }
    }
}

$fingerprintAfter = Get-AgentFingerprint -Root $root
if ($fingerprintBefore.Hash -ne $fingerprintAfter.Hash) {
    $results += [pscustomobject]@{
        Index       = ($results.Count + 1)
        Name        = 'Working tree unchanged during validation'
        Kind        = 'fingerprint'
        Command     = ''
        Arguments   = @()
        ExitCode    = 1
        Seconds     = 0.0
        LogPath     = ''
        LogRelative = ''
        Failure     = 'Files in the working tree changed while the checks ran. See git status.'
        Warnings    = @()
    }
}

$totalStopwatch.Stop()
$failed = @($results | Where-Object { $_.ExitCode -ne 0 })
$overall = 'PASS'
if ($failed.Count -gt 0) { $overall = 'FAIL' }

$gitStatusText = ''
$gitDiffStatText = ''
if ($gitBefore.IsRepo) {
    $gitStatusText = (Invoke-AgentGitCapture -Root $root -Arguments @('status', '--short')).Text
    $gitDiffStatText = (Invoke-AgentGitCapture -Root $root -Arguments @('diff', '--stat')).Text
}

$markdown = New-ValidationMarkdown -Mode $mode -Overall $overall -StartedAt $startedAt `
    -GitBefore $gitBefore -Fingerprint $fingerprintAfter -Results $results `
    -GitStatusText $gitStatusText -GitDiffStatText $gitDiffStatText `
    -LogDirectoryRelative $logDirectoryRelative -TotalSeconds $totalStopwatch.Elapsed.TotalSeconds

Write-AgentTextFileAtomic -Path (Join-Path $agentDirectory 'VALIDATION.md') -Text $markdown

Write-Host ''
if ($overall -eq 'PASS') {
    Write-Host ('Validation: PASS ({0} checks, {1})' -f $results.Count, (Format-AgentDuration $totalStopwatch.Elapsed.TotalSeconds)) -ForegroundColor Green
} else {
    Write-Host ('Validation: FAIL ({0} of {1} checks failed, {2})' -f $failed.Count, $results.Count, (Format-AgentDuration $totalStopwatch.Elapsed.TotalSeconds)) -ForegroundColor Red
}
Write-Host 'Report: agent/VALIDATION.md'
Write-Host ('Logs:   {0}' -f $logDirectoryRelative)
Write-Host ''

if ($overall -ne 'PASS') { exit 1 }
exit 0
