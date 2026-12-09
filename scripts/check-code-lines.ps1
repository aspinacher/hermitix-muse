# check-code-lines.ps1 - enforce the 800-line cap on every hand-maintained source file (2026-12-09)
#
# Purpose: rule 22 caps a single code file at 800 lines. The rule was previously **bare** —
#   enforced only by people remembering it, so MuseService.java silently grew to 808 lines
#   (the explicit-negative-feedback change pushed it over) with no gate step noticing.
#   Same pattern as the other drifts this session fixed: a constraint without a check is
#   not a constraint.
#
# Usage: pwsh -File scripts/check-code-lines.ps1
#   -MaxLines 800   line cap (default 800)
# Exit: 0 = every checked file is within the cap; 1 = N oversized files listed.
#
# Scope (deliberate, not accidental):
#   * checked: *.rs and *.java — the languages rule 22 calls "code files".
#   * excluded by nature: generated lock files (Cargo.lock) — regenerating them is not a fix.
#   * excluded but REGISTERED below: *.sql migration scripts — they are data/DDL scripts rather
#     than code, and a single migration may legitimately carry a large DDL table. Each one is
#     named explicitly so the exclusion is visible and reviewable rather than a silent blanket.
#
# Line counting convention: LF count (same as `wc -l`).

param(
    [int]$MaxLines = 800
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

# Registered exceptions: path fragment => reason (kept visible for review, not silently skipped).
$registeredExclusions = @(
    [pscustomobject]@{
        Pattern = 'server\src\main\resources\db\migration\'
        Why = 'SQL 迁移脚本按规则22⑧属数据/DDL 脚本而非「代码文件」；单份迁移可合法携带大表 DDL。'
    }
)

$sourceRoots = @(
    (Join-Path $root 'crates'),
    (Join-Path $root 'apps'),
    (Join-Path $root 'server')
) | Where-Object { Test-Path -LiteralPath $_ -PathType Container }

$files = @()
foreach ($sourceRoot in $sourceRoots) {
    $all = Get-ChildItem -LiteralPath $sourceRoot -Recurse -File |
        Where-Object { $_.FullName -notmatch '[\\/]target[\\/]' }
    $files += $all | Where-Object { $_.Extension -in @('.rs', '.java') }
}

$oversized = @()
$excluded = @()
foreach ($file in $files) {
    $relative = $file.FullName.Replace($root + '\', '')
    $skip = $null
    foreach ($exception in $registeredExclusions) {
        if ($relative -like ('*' + $exception.Pattern + '*')) { $skip = $exception }
    }
    if ($null -ne $skip) { $excluded += $relative; continue }
    $text = [System.IO.File]::ReadAllText($file.FullName)
    $lines = ([regex]::Matches($text, "`n")).Count
    if ($lines -gt $MaxLines) {
        $oversized += [pscustomobject]@{ Path = $relative; Lines = $lines }
    }
}

Write-Host ('code line check: ' + $files.Count + ' file(s) scanned, ' + $excluded.Count + ' registered exclusion(s)')
if ($oversized.Count -gt 0) {
    Write-Host ('oversized source files: ' + $oversized.Count + ' file(s) over ' + $MaxLines + ' lines')
    foreach ($item in ($oversized | Sort-Object Lines -Descending)) {
        Write-Host ('  - ' + $item.Path + '  ' + $item.Lines + ' lines')
    }
    exit 1
}

Write-Host ('code line check OK: every checked file within ' + $MaxLines + ' lines')
exit 0