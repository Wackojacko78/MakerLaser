# Shared helpers for the MakerLaser agent workflow scripts.
# Dot-sourced by agent-verify.ps1, agent-status.ps1, agent-new-task.ps1 and agent-finish.ps1.
# Compatible with Windows PowerShell 5.1 and PowerShell 7. Keep this file ASCII-only: Windows
# PowerShell reads a BOM-less .ps1 as ANSI.

Set-StrictMode -Version Latest

# The sections agent/REPORT.md must contain. Compared case-insensitively, ignoring a leading
# number such as "## 3. Implementation".
$script:AgentReportSections = @(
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
    'Recommended next step'
)

function Get-AgentRepoRoot {
    # The scripts live in <repo>/scripts, so the repository root is their parent folder. This
    # works from any current directory and with spaces in the path.
    param([Parameter(Mandatory = $true)][string]$ScriptDirectory)
    $resolved = Resolve-Path -LiteralPath (Split-Path -Parent $ScriptDirectory)
    return $resolved.Path
}

function Read-AgentTextFile {
    param([Parameter(Mandatory = $true)][string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $null }
    return [System.IO.File]::ReadAllText($Path)
}

function Write-AgentTextFileAtomic {
    # Writes UTF-8 without BOM to a temporary file in the same folder, then replaces the target.
    # A failed write never leaves a half-written document behind.
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$Text
    )
    $directory = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Path $directory -Force | Out-Null
    }
    $temporary = Join-Path $directory ('.' + (Split-Path -Leaf $Path) + '.tmp-' + [guid]::NewGuid().ToString('N'))
    $encoding = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($temporary, $Text, $encoding)
    try {
        if (Test-Path -LiteralPath $Path) {
            try {
                [System.IO.File]::Replace($temporary, $Path, $null)
            } catch {
                Move-Item -LiteralPath $temporary -Destination $Path -Force
            }
        } else {
            Move-Item -LiteralPath $temporary -Destination $Path
        }
    } finally {
        if (Test-Path -LiteralPath $temporary) {
            Remove-Item -LiteralPath $temporary -Force
        }
    }
}

function Get-AgentField {
    # Reads a Markdown field line: "- **Name:** value", "Name: value" or "- Name: value".
    # Returns $null when the field is absent.
    param(
        [AllowNull()][string]$Text,
        [Parameter(Mandatory = $true)][string]$Name
    )
    if ([string]::IsNullOrWhiteSpace($Text)) { return $null }
    # The colon may be inside the bold ("**Status:** value"), outside it ("**Status**: value")
    # or there may be no bold at all ("Status: value").
    $pattern = '(?im)^\s*(?:[-*+]\s*)?(?:\*\*)?' + [regex]::Escape($Name) + '(?::\*\*|\*\*:|\:)\s*(.*?)\s*$'
    $match = [regex]::Match($Text, $pattern)
    if ($match.Success) {
        $value = $match.Groups[1].Value.Trim()
        # "**Status:** **COMPLETE**" reads the same as "**Status:** COMPLETE".
        $bold = [regex]::Match($value, '^\*\*(.+?)\*\*$')
        if ($bold.Success) { $value = $bold.Groups[1].Value.Trim() }
        return $value
    }
    return $null
}

function Get-AgentTitle {
    # The task title: the first level-one heading, or, when the document has no heading, its
    # first ordinary line. The task files are sometimes written without the template's "#"
    # (the SVG colour task starts with a plain title line), and that must not look like a
    # missing file.
    param([AllowNull()][string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return $null }
    $match = [regex]::Match($Text, '(?m)^#\s+(.+?)\s*$')
    if ($match.Success) { return $match.Groups[1].Value.Trim() }
    foreach ($line in ($Text -split "`r?`n")) {
        $candidate = $line.Trim()
        if ($candidate -eq '' -or $candidate -eq '---') { continue }
        if ($candidate -match '^[#<|]') { continue }
        if ($candidate -match '^[-*+]\s') { continue }
        # A metadata line, not a title ("Status: IN PROGRESS", "Created: ...", ...).
        if ($candidate -match '^(?i:status|created|branch|base commit|owner|title|task)\s*:') { continue }
        return $candidate
    }
    return $null
}

function Get-AgentTaskAssessment {
    # Four states, so a status line can tell a missing file from an unreadable one:
    #   missing  - no agent/TASK.md at all
    #   untitled - the file exists but no title could be read
    #   unstated - a title, but no Status field
    #   valid    - title and status
    # Deliberately untyped: a [string] parameter turns $null (no file) into "" (empty file).
    param([AllowNull()]$Text)
    $exists = ($null -ne $Text)
    $title = Get-AgentTitle -Text $Text
    $status = Get-AgentField -Text $Text -Name 'Status'
    $state = 'missing'
    if ($exists) {
        if ([string]::IsNullOrWhiteSpace($title)) { $state = 'untitled' }
        elseif ([string]::IsNullOrWhiteSpace($status)) { $state = 'unstated' }
        else { $state = 'valid' }
    }
    return [pscustomobject]@{
        Exists = $exists
        Title  = $title
        Status = $status
        State  = $state
    }
}

function Get-AgentSectionText {
    # The body under a Markdown heading such as "## Hardware validation status", up to the next
    # heading. Returns $null when the section is absent.
    param(
        [AllowNull()][string]$Text,
        [Parameter(Mandatory = $true)][string]$Name
    )
    if ([string]::IsNullOrWhiteSpace($Text)) { return $null }
    $pattern = '(?ims)^#{1,6}\s+(?:\d+[.)]\s*)?' + [regex]::Escape($Name) + '\s*:?\s*$(.*?)(?=^#{1,6}\s+|\z)'
    $match = [regex]::Match($Text, $pattern)
    if ($match.Success) { return $match.Groups[1].Value.Trim() }
    return $null
}

function Get-AgentSafeName {
    param(
        [AllowNull()][string]$Text,
        [int]$MaxLength = 60
    )
    if ([string]::IsNullOrWhiteSpace($Text)) { return 'task' }
    $name = $Text.ToLowerInvariant()
    $name = $name -replace '[^a-z0-9._-]+', '-'
    $name = $name -replace '-{2,}', '-'
    $name = $name.Trim([char[]]'-._')
    if ($name.Length -gt $MaxLength) {
        $name = $name.Substring(0, $MaxLength).TrimEnd([char[]]'-._')
    }
    if ([string]::IsNullOrWhiteSpace($name)) { return 'task' }
    return $name
}

function Get-AgentRelativePath {
    param(
        [Parameter(Mandatory = $true)][string]$Root,
        [Parameter(Mandatory = $true)][string]$Path
    )
    $separators = [char[]]@('\', '/')
    $rootFull = [System.IO.Path]::GetFullPath($Root).TrimEnd($separators)
    $pathFull = [System.IO.Path]::GetFullPath($Path)
    if ($pathFull.StartsWith($rootFull, [System.StringComparison]::OrdinalIgnoreCase)) {
        $relative = $pathFull.Substring($rootFull.Length)
        return ($relative.TrimStart($separators) -replace '\\', '/')
    }
    return ($pathFull -replace '\\', '/')
}

function Remove-AgentAnsi {
    # Strips ANSI escape sequences and control characters so terminal output cannot corrupt
    # Markdown. Works on PowerShell 5.1, where `e is not an escape.
    param([AllowNull()][string]$Text)
    if ($null -eq $Text) { return '' }
    $escape = [char]27
    $clean = $Text -replace ([regex]::Escape([string]$escape) + '\[[0-9;?]*[ -/]*[@-~]'), ''
    $clean = $clean -replace ([regex]::Escape([string]$escape) + '\][^\x07]*(\x07|\x1b\\)'), ''
    $clean = $clean -replace '[\x00-\x08\x0B\x0C\x0E-\x1F]', ''
    return $clean
}

function Format-AgentDuration {
    param([double]$Seconds)
    return $Seconds.ToString('0.0', [System.Globalization.CultureInfo]::InvariantCulture) + ' s'
}

function Invoke-AgentGitCapture {
    # Runs git and returns its exit code and combined output. Never throws for a git failure.
    param(
        [Parameter(Mandatory = $true)][string]$Root,
        [Parameter(Mandatory = $true)][string[]]$Arguments
    )
    $previous = $ErrorActionPreference
    Push-Location -LiteralPath $Root
    try {
        $ErrorActionPreference = 'Continue'
        $output = & git @Arguments 2>&1
        $code = $LASTEXITCODE
        if ($null -eq $code) { $code = 0 }
        $text = (@($output) | ForEach-Object { $_.ToString() }) -join "`n"
        return [pscustomobject]@{ ExitCode = $code; Text = $text }
    } finally {
        $ErrorActionPreference = $previous
        Pop-Location
    }
}

function Get-AgentGitState {
    param([Parameter(Mandatory = $true)][string]$Root)
    $inside = Invoke-AgentGitCapture -Root $Root -Arguments @('rev-parse', '--is-inside-work-tree')
    if ($inside.ExitCode -ne 0 -or $inside.Text.Trim() -ne 'true') {
        return [pscustomobject]@{
            IsRepo   = $false
            Branch   = ''
            Commit   = ''
            Short    = ''
            Dirty    = $false
            Status   = @()
        }
    }
    $branch = (Invoke-AgentGitCapture -Root $Root -Arguments @('rev-parse', '--abbrev-ref', 'HEAD')).Text.Trim()
    $commit = (Invoke-AgentGitCapture -Root $Root -Arguments @('rev-parse', 'HEAD')).Text.Trim()
    $short = (Invoke-AgentGitCapture -Root $Root -Arguments @('rev-parse', '--short', 'HEAD')).Text.Trim()
    $statusText = (Invoke-AgentGitCapture -Root $Root -Arguments @('status', '--porcelain')).Text
    $status = @()
    if (-not [string]::IsNullOrWhiteSpace($statusText)) {
        $status = @($statusText -split "`n" | Where-Object { $_.Trim() -ne '' })
    }
    return [pscustomobject]@{
        IsRepo = $true
        Branch = $branch
        Commit = $commit
        Short  = $short
        Dirty  = ($status.Count -gt 0)
        Status = $status
    }
}

function Get-AgentFingerprint {
    # A content hash of the working tree (tracked and untracked, but not ignored files), plus
    # HEAD and the branch name. Files that are written after validation by design (the report,
    # the hardware checklist, the validation summary and raw logs) are excluded, so a passing
    # validation can be reused for the handoff but never after a source change.
    param([Parameter(Mandatory = $true)][string]$Root)

    $excluded = @(
        'agent/logs/',
        'agent/VALIDATION.md',
        'agent/REPORT.md',
        'agent/HARDWARE_TEST.md',
        'verification.log'
    )
    $gitState = Get-AgentGitState -Root $Root
    $paths = @()
    if ($gitState.IsRepo) {
        $listed = Invoke-AgentGitCapture -Root $Root -Arguments @('ls-files', '--cached', '--others', '--exclude-standard')
        if ($listed.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($listed.Text)) {
            $paths = @($listed.Text -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
        }
    }
    if ($paths.Count -eq 0) {
        $skipDirectories = @('.git', 'node_modules', 'target', 'dist', 'dist-ssr', 'coverage', 'gen', '.vite')
        $files = @(Get-ChildItem -LiteralPath $Root -Recurse -File -Force -ErrorAction SilentlyContinue)
        foreach ($file in $files) {
            $relative = Get-AgentRelativePath -Root $Root -Path $file.FullName
            $parts = $relative -split '/'
            $skipped = $false
            foreach ($part in $parts) {
                if ($skipDirectories -contains $part) { $skipped = $true; break }
            }
            if (-not $skipped) { $paths += $relative }
        }
    }

    $lines = New-Object System.Collections.Generic.List[string]
    foreach ($relative in ($paths | Sort-Object -Unique)) {
        $isExcluded = $false
        foreach ($prefix in $excluded) {
            if ($relative -eq $prefix -or $relative.StartsWith($prefix)) { $isExcluded = $true; break }
        }
        if ($isExcluded) { continue }
        $full = Join-Path -Path $Root -ChildPath ($relative -replace '/', [System.IO.Path]::DirectorySeparatorChar)
        if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }
        $fileHash = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash
        $lines.Add($relative + ':' + $fileHash)
    }
    $head = ''
    $branch = ''
    if ($gitState.IsRepo) {
        $head = $gitState.Commit
        $branch = $gitState.Branch
    }
    $lines.Add('HEAD:' + $head)
    $lines.Add('BRANCH:' + $branch)
    $fileCount = [Math]::Max(0, $lines.Count - 2)

    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [System.Text.Encoding]::UTF8.GetBytes(($lines -join "`n"))
        $hashBytes = $sha.ComputeHash($bytes)
        $hex = [System.BitConverter]::ToString($hashBytes).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
    return [pscustomobject]@{
        Hash      = $hex
        FileCount = $fileCount
        Head      = $head
        Branch    = $branch
    }
}

function Get-AgentValidationState {
    # Reads the machine-readable block that agent-verify.ps1 writes into agent/VALIDATION.md.
    param([AllowNull()][string]$Text)
    $state = [ordered]@{
        Mode        = 'NONE'
        Result      = 'NONE'
        Fingerprint = ''
        Head        = ''
        Branch      = ''
        Generated   = ''
    }
    if ([string]::IsNullOrWhiteSpace($Text)) { return [pscustomobject]$state }
    $block = [regex]::Match($Text, '(?s)<!--\s*agent-validation\s*(.*?)-->')
    if (-not $block.Success) {
        $mode = Get-AgentField -Text $Text -Name 'Mode'
        $result = Get-AgentField -Text $Text -Name 'Overall result'
        if ($mode) { $state.Mode = $mode.Trim([char[]]@('*', ' ')).ToUpperInvariant() }
        if ($result) { $state.Result = $result.Trim([char[]]@('*', ' ')).ToUpperInvariant() }
        return [pscustomobject]$state
    }
    foreach ($line in ($block.Groups[1].Value -split "`r?`n")) {
        $match = [regex]::Match($line, '^\s*([A-Za-z][A-Za-z0-9_-]*)\s*:\s*(.*?)\s*$')
        if (-not $match.Success) { continue }
        $key = $match.Groups[1].Value.ToLowerInvariant()
        $value = $match.Groups[2].Value
        switch ($key) {
            'mode' { $state.Mode = $value.ToUpperInvariant() }
            'result' { $state.Result = $value.ToUpperInvariant() }
            'fingerprint' { $state.Fingerprint = $value }
            'head' { $state.Head = $value }
            'branch' { $state.Branch = $value }
            'generated' { $state.Generated = $value }
        }
    }
    return [pscustomobject]$state
}

function Get-AgentHardwareAssessment {
    # Reads the user-editable hardware checklist. A PASS is accepted only when every numbered
    # test row says PASS and the user filled in "Recorded by".
    param([AllowNull()][string]$Text)

    $statusText = $null
    $recordedBy = $null
    $rows = @()
    if (-not [string]::IsNullOrWhiteSpace($Text)) {
        $statusText = Get-AgentField -Text $Text -Name 'Final hardware-verification status'
        $recordedBy = Get-AgentField -Text $Text -Name 'Recorded by'
        foreach ($line in ($Text -split "`r?`n")) {
            if ($line -match '^\s*\|\s*(\d+)\s*\|') {
                $cells = @($line.Trim().Trim([char[]]@('|')) -split '\|' | ForEach-Object { $_.Trim() })
                if ($cells.Count -ge 5) {
                    $rows += [pscustomobject]@{
                        Number = $cells[0]
                        Result = $cells[4].ToUpperInvariant()
                    }
                }
            }
        }
    }

    $value = 'UNKNOWN'
    if (-not [string]::IsNullOrWhiteSpace($statusText)) {
        $upper = $statusText.ToUpperInvariant()
        foreach ($candidate in @('NOT APPLICABLE', 'HARDWARE REQUIRED', 'NOT RUN', 'PASS', 'FAIL')) {
            if ($upper.StartsWith($candidate)) { $value = $candidate; break }
        }
    }

    $problems = @()
    if ($value -eq 'PASS') {
        if ($rows.Count -eq 0) {
            $problems += 'PASS is claimed but there are no numbered test rows'
        }
        foreach ($row in $rows) {
            if ($row.Result -ne 'PASS') {
                $shown = $row.Result
                if ([string]::IsNullOrWhiteSpace($shown)) { $shown = 'blank' }
                $problems += ('test {0} is {1}, not PASS' -f $row.Number, $shown)
            }
        }
        if ([string]::IsNullOrWhiteSpace($recordedBy) -or $recordedBy -match '<|\{\{') {
            $problems += 'Recorded by is not filled in'
        }
    }

    $terminal = ($value -eq 'NOT APPLICABLE') -or ($value -eq 'PASS' -and $problems.Count -eq 0)
    return [pscustomobject]@{
        Status     = $value
        Raw        = $statusText
        Rows       = $rows
        RecordedBy = $recordedBy
        Problems   = $problems
        Terminal   = $terminal
    }
}

function Get-AgentReportMissingSections {
    param([AllowNull()][string]$Text)
    if ([string]::IsNullOrWhiteSpace($Text)) { return @($script:AgentReportSections) }
    $headings = @()
    foreach ($match in [regex]::Matches($Text, '(?m)^#{1,6}\s+(.+?)\s*$')) {
        $heading = $match.Groups[1].Value.Trim()
        $heading = $heading -replace '^\d+[.)]\s*', ''
        $heading = $heading.TrimEnd([char[]]@(':')).Trim().ToLowerInvariant()
        $headings += $heading
    }
    $missing = @()
    foreach ($section in $script:AgentReportSections) {
        $needle = $section.ToLowerInvariant()
        $found = $false
        foreach ($heading in $headings) {
            if ($heading -eq $needle -or $heading.StartsWith($needle + ' ') -or $heading.StartsWith($needle + ':')) {
                $found = $true
                break
            }
        }
        if (-not $found) { $missing += $section }
    }
    return $missing
}

function Get-AgentReportAssessment {
    param([AllowNull()][string]$Text)
    $missing = @(Get-AgentReportMissingSections -Text $Text)
    $hasPlaceholders = $false
    if (-not [string]::IsNullOrWhiteSpace($Text) -and $Text -match '\{\{[^}]+\}\}') {
        $hasPlaceholders = $true
    }
    return [pscustomobject]@{
        Missing         = $missing
        HasPlaceholders = $hasPlaceholders
        Complete        = ($missing.Count -eq 0 -and -not $hasPlaceholders)
    }
}
