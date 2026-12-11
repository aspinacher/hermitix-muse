param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-settings-key-inventory.ps1 - the settings key inventory must match the migrations (2026-12-11)
#
# Purpose: muse_setting had 38 live keys and nothing listed them: the contract mentioned one key in a single
#   413 description, the architecture document mentioned none, and the release runbook listed only checks.
#   An operator could not find out which knobs exist or what their defaults are, and the newly added oversized
#   request close grace would have shipped invisible. docs/方案文档/设置键总表.md now lists every live key with
#   its default, type, range, purpose and source migration, and scripts/generate-settings-key-inventory.ps1
#   regenerates it from the migrations.
#
#   This check compares the table with the migrations in both directions:
#     (a) every key the table lists as live must be registered by a migration;
#     (b) every key the migrations leave live must be listed in the table;
#     (c) the table must not list a key that a later migration removed (V15 removed the combo.* keys);
#     (d) a removed key pattern must be documented in the table's "已下线的键" section.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-settings-key-inventory.ps1
# Exit: 0 = the inventory matches the migrations; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$insertPattern = "\('(?<key>[a-z][a-z0-9_.]*)',\s*'(?<value>[^']*)',\s*'(?<type>[a-z]+)'(?:,\s*(?<min>-?\d+))?(?:,\s*(?<max>-?\d+))?,\s*'(?<desc>[^']*)'\)"
$deletePattern = "DELETE\s+FROM\s+muse_setting\s+WHERE\s+setting_key\s+LIKE\s+'(?<pattern>[^']*)'"

$liveByKey = @{}
$removedPatterns = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\resources\db\migration') -File -Filter '*.sql' | Sort-Object Name)) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, $insertPattern)) {
        $liveByKey[$match.Groups['key'].Value] = $file.Name
    }
    foreach ($match in [regex]::Matches($text, $deletePattern)) {
        $pattern = $match.Groups['pattern'].Value
        $removedPatterns += $pattern
        $wildcard = $pattern.Replace('%', '*')
        foreach ($key in @($liveByKey.Keys)) {
            if ($key -like $wildcard) { $liveByKey.Remove($key) }
        }
    }
}
$liveKeys = @($liveByKey.Keys | Sort-Object)

$tablePath = Join-Path $root 'docs\方案文档\设置键总表.md'
if (-not (Test-Path -LiteralPath $tablePath -PathType Leaf)) {
    $problems += 'docs\方案文档\设置键总表.md is missing (run scripts/generate-settings-key-inventory.ps1)'
} else {
    $tableText = [System.IO.File]::ReadAllText($tablePath)
    $tableKeys = @()
    foreach ($match in [regex]::Matches($tableText, '(?m)^\|\s*`(?<k>[a-z][a-z0-9_.]*)`\s*\|')) {
        $tableKeys += $match.Groups['k'].Value
    }
    $tableKeys = @($tableKeys | Sort-Object -Unique)
    foreach ($key in $liveKeys) {
        if ($tableKeys -notcontains $key) { $problems += ('the live setting key ' + $key + ' is not listed in the settings key inventory') }
    }
    foreach ($key in $tableKeys) {
        if ($liveKeys -notcontains $key) { $problems += ('the settings key inventory lists ' + $key + ' but no migration leaves that key live') }
    }
    foreach ($pattern in $removedPatterns) {
        if (-not $tableText.Contains($pattern)) {
            $problems += ('the removed setting key pattern ' + $pattern + ' is not documented in the inventory')
        }
    }
}

Write-Host ('settings key inventory check: ' + $liveKeys.Count + ' live key(s) in the migrations compared with the inventory')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' inventory mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: run scripts/generate-settings-key-inventory.ps1 after changing the settings migrations.'
    exit 1
}
Write-Host 'OK: the settings key inventory matches the migrations in both directions'
exit 0
