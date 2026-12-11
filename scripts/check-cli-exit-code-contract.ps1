param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-cli-exit-code-contract.ps1 - the exit code contract must stay in sync with the help text (2026-12-11)
#
# Purpose: scripts branch on the process exit code, so the meaning of every code is part of the public contract.
#   The implementation defines it once (commands.rs: EXIT_OK / EXIT_USAGE / EXIT_CONNECTION / EXIT_BUSINESS /
#   EXIT_INTERNAL) and `musectl --help` spells it out in one line:
#     "退出码：0 成功 · 2 用法/本地错误 · 3 连接失败 · 4 服务端业务拒绝 · 5 服务端内部错误"
#   A 2026-12-11 audit found the two in sync (0/2/3/4/5), but nothing kept them in sync: adding a code without
#   mentioning it in the help would silently make one branch of every script unreachable.
#
#   This check compares both directions:
#     (a) every EXIT_* constant must appear in the help line;
#     (b) every number the help line lists must exist as an EXIT_* constant.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-cli-exit-code-contract.ps1
# Exit: 0 = the exit code contract and the help text agree; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$cliFiles = Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter '*.rs'
$constants = @{}
$helpNumbers = @()

foreach ($file in $cliFiles) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    foreach ($line in $lines) {
        if ($line -match 'const\s+(?<n>EXIT_[A-Z_]+)\s*:\s*i32\s*=\s*(?<v>\d+)') {
            $constants[$Matches['n']] = [int]$Matches['v']
        }
        if ($line -match '退出码：') {
            foreach ($match in [regex]::Matches($line, '(?<v>\d+)\s+(?:成功|用法|连接|服务端|本地|业务|内部)')) {
                $helpNumbers += [int]$match.Groups['v'].Value
            }
        }
    }
}
$helpNumbers = @($helpNumbers | Sort-Object -Unique)
$constantValues = @($constants.Values | Sort-Object -Unique)

if ($constants.Count -eq 0) {
    $problems += 'no EXIT_* exit code constants were found in the CLI sources'
} elseif ($helpNumbers.Count -eq 0) {
    $problems += 'the --help text does not state the exit code contract'
} else {
    foreach ($value in $constantValues) {
        if ($helpNumbers -notcontains $value) {
            $problems += ('the exit code ' + $value + ' exists as a constant but the --help text does not mention it')
        }
    }
    foreach ($value in $helpNumbers) {
        if ($constantValues -notcontains $value) {
            $problems += ('the --help text lists the exit code ' + $value + ' but no EXIT_* constant uses it')
        }
    }
    if ($constantValues -contains 1) {
        $problems += 'the exit code 1 is reserved for generic failures in most tools; use the explicit EXIT_* values instead'
    }
}

Write-Host ('CLI exit code contract check: constants=[' + ($constantValues -join ',') + '] help=[' + ($helpNumbers -join ',') + ']')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' exit code contract mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the EXIT_* constants and the --help exit code line on the same set.'
    exit 1
}
Write-Host 'OK: the exit code constants and the --help contract agree'
exit 0
