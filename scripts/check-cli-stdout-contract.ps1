param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-cli-stdout-contract.ps1 - every JSON-emitting command must be documented (2026-12-11)
#
# Purpose: `musectl --output json` is a published contract, and a script consumes stdout just like stderr. The
#   contract document used to describe only the failure side plus two examples, so the shape of draws,
#   materials, favorites and the rest was nowhere to be found. The document now carries a table of the
#   successful stdout shape per command, and this check keeps that table complete.
#
#   The command list comes from the clap Command enum in cli.rs. A command that can print JSON but is missing
#   from the table is reported, because that is exactly the gap this check exists to close. The two commands
#   that never print JSON (config and completions) are listed explicitly, so a future command has to be
#   classified rather than silently omitted.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-cli-stdout-contract.ps1
# Exit: 0 = every JSON-emitting command is documented; 1 = N undocumented commands listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# Commands that never write JSON to stdout.
$nonJsonCommands = @('config', 'completions')

$cliFile = Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter 'cli.rs' | Select-Object -First 1
if ($null -eq $cliFile) {
    $problems += 'the CLI command definition (cli.rs) was not found'
} else {
    $commands = @()
    $inEnum = $false
    foreach ($line in [System.IO.File]::ReadAllLines($cliFile.FullName)) {
        if ($line -match 'pub enum Command\s*\{') { $inEnum = $true; continue }
        if (-not $inEnum) { continue }
        if ($line -match '^\}') { break }
        if ($line -match '^\s{4}(?<n>[A-Z][A-Za-z0-9_]*)(\(|\s*\{|,)') {
            # clap renders the variant as kebab-case on the command line (DrawNote -> draw-note).
            $raw = $Matches['n']
            $name = [regex]::Replace($raw, '(?<!^)([A-Z])', '-$1').ToLowerInvariant()
            if ($commands -notcontains $name) { $commands += $name }
        }
    }

    $docPath = Join-Path $root 'docs\方案文档\重构治理规划-2026-12-09-机器可读契约.md'
    if (-not (Test-Path -LiteralPath $docPath -PathType Leaf)) {
        $problems += 'the machine-readable contract document is missing'
    } else {
        $docText = [System.IO.File]::ReadAllText($docPath)
        if (-not $docText.Contains('成功侧 stdout 形状')) {
            $problems += 'the contract document has no "成功侧 stdout 形状" section'
        }
        $documented = @()
        foreach ($match in [regex]::Matches($docText, '(?m)^\|\s*`(?<c>[a-z][a-z-]*)`\s*\|')) {
            $name = $match.Groups['c'].Value
            if ($documented -notcontains $name) { $documented += $name }
        }
        foreach ($name in $commands) {
            if ($nonJsonCommands -contains $name) { continue }
            if ($documented -notcontains $name) {
                $problems += ('the command ' + $name + ' can print JSON on stdout but is not listed in the contract document shape table')
            }
        }
        foreach ($name in $documented) {
            if ($commands -notcontains $name) {
                $problems += ('the contract document lists the stdout shape of ' + $name + ' but no such CLI command exists')
            }
        }
    }
}

Write-Host ('CLI stdout contract check: command list compared with the documented stdout shape table')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stdout contract problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: add the command to the documented stdout shape table, or remove it from the command list.'
    exit 1
}
Write-Host 'OK: every JSON-emitting CLI command has a documented stdout shape'
exit 0
