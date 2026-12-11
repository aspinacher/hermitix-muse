param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-settings-consumer-column.ps1 - the inventory's consumer column must match the server sources (2026-12-12)
#
# Purpose: docs/方案文档/设置键总表.md names, for every setting key, the server class that reads it (消费方). An
#   operator changing a value needs to know what that change touches, so the column must not drift from the code.
#   The column is generated from the sources, but a hand edit or a renamed class would silently make the table lie.
#
#   This check recomputes the consumer for every listed key and compares it with the table:
#     * a key read by one or more server classes must name exactly those classes;
#     * a key no server class reads must be marked as client-only;
#     * the column must exist at all (a missing column is a silent loss of the information).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-settings-consumer-column.ps1
# Exit: 0 = the consumer column agrees with the sources; 1 = N disagreements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$inventory = Join-Path $root 'docs\方案文档\设置键总表.md'
if (-not (Test-Path -LiteralPath $inventory -PathType Leaf)) {
    Write-Host 'FAILED: the settings key inventory is missing'
    exit 1
}

$serverSources = @()
foreach ($source in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $serverSources += [pscustomobject]@{
        name = $source.Name -replace '\.java$', ''
        text = [System.IO.File]::ReadAllText($source.FullName)
    }
}
function Get-Consumers {
    param([string]$Key)
    $readers = @()
    foreach ($source in $serverSources) {
        if ($source.text -match ('setting(Int)?\("' + [regex]::Escape($Key) + '"')) { $readers += $source.name }
    }
    if ($readers.Count -eq 0) { return '仅客户端（bootstrap 全量下发，服务端不直接读取）' }
    return (($readers | Sort-Object -Unique) -join '、')
}

$table = [System.IO.File]::ReadAllText($inventory)
if (-not $table.Contains('消费方（读取该键的服务端类）')) {
    $problems += 'the inventory has no consumer column (regenerate it with scripts/generate-settings-key-inventory.ps1)'
}

$checked = 0
foreach ($line in [System.IO.File]::ReadAllLines($inventory)) {
    $m = [regex]::Match($line, '(?m)^\|\s*`(?<key>[a-z][a-z0-9_.]*)`\s*\|')
    if (-not $m.Success) { continue }
    $key = $m.Groups['key'].Value
    $cells = $line.Split('|')
    # The row is | key | default | type | min | max | purpose | timing | consumer | migration |, and Split('|') puts
    # an empty string at index 0, so the consumer cell is at index 8.
    if ($cells.Length -lt 10) { continue }
    $actual = $cells[8].Trim()
    $expected = Get-Consumers $key
    $checked++
    if ($actual -ne $expected) {
        $problems += ('the inventory names the consumer of ' + $key + ' as "' + $actual + '" but the sources say "' + $expected + '"')
    }
}
if ($checked -eq 0) {
    $problems += 'the inventory lists no key rows (the consumer column could not be checked)'
}

Write-Host ('settings consumer column check: ' + $checked + ' key(s) compared with the server sources')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' consumer column disagreement(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: regenerate the inventory with scripts/generate-settings-key-inventory.ps1.'
    exit 1
}
Write-Host 'OK: every key names the consumer the sources agree with'
exit 0
