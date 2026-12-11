param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-preference-selector-limits-parity.ps1 - both preference-selector limits must be checked on both ends (2026-12-12)
#
# Purpose: the server checks the preference selector against preference.selector.max.entries TWICE: once for the
#   selected material ids ("单条偏好最多关联 N 个词条") and once for the tag rules, include + exclude together
#   ("标签规则最多 N 个标签"). The desktop client only checked the first one, so a user who entered too many tag
#   rules got through the client and was rejected by the server with no local hint. On 2026-12-12 the client gained the
#   second check; this check keeps both ends covering both limits.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-preference-selector-limits-parity.ps1
# Exit: 0 = both ends check both limits; 1 = N missing checks listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\service\MusePreferenceAdmin.java'
$clientPath = Join-Path $root 'apps\desktop\src\ui_prefs.rs'
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MusePreferenceAdmin.java is missing'; exit 1 }
if (-not (Test-Path -LiteralPath $clientPath -PathType Leaf)) { Write-Host 'FAILED: the desktop ui_prefs.rs is missing'; exit 1 }

$server = [System.IO.File]::ReadAllText($serverPath)
$client = [System.IO.File]::ReadAllText($clientPath)

# Server: the selected-entry limit and the tag-rule limit are separate checks.
if ($server -notmatch 'uniqueEntries\.size\(\)\s*>\s*selectorMax') {
    $problems += 'the server no longer checks the selected-entry limit (uniqueEntries.size() > selectorMax)'
}
if ($server -notmatch 'tagInclude\.size\(\)\s*\+\s*tagExclude\.size\(\)\s*>\s*selectorMax') {
    $problems += 'the server no longer checks the tag-rule limit (include + exclude > selectorMax)'
}

# Client: both limits must be checked before the request is sent, and the comparison must be the condition of an
# `if` so that disabling the check (for example `if false && ...`) is caught.
$clientChecksEntries = $client -match 'if\s+entry_ids\.len\(\)\s*>\s*selector_max'
if (-not $clientChecksEntries) {
    $problems += 'the desktop client no longer checks the selected-entry limit (entry_ids.len() > selector_max)'
}
# The client may either compare the summed length directly or compare a pre-computed total; both are the same rule.
# The comparison must be the condition of an `if` so that disabling the check (for example `if false && ...`) is caught.
$clientChecksTagRule = ($client -match 'if\s+include\.len\(\)\s*\+\s*exclude\.len\(\)\s*>\s*selector_max') -or
    ($client -match 'if\s+tag_rule_count\s*>\s*selector_max')
if (-not $clientChecksTagRule) {
    $problems += 'the desktop client no longer checks the tag-rule limit (include + exclude > selector_max)'
}

# The client-side rule must be covered by a unit test.
if ($client -notmatch 'selector_limits_reject_too_many_tag_rules') {
    $problems += 'the desktop client has no unit test for the tag-rule limit'
}

Write-Host 'preference selector limits check: both ends checked against the server source'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' preference selector limit problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the client checks aligned with MusePreferenceAdmin and keep their unit tests.'
    exit 1
}
Write-Host 'OK: both ends check both preference selector limits, and the client keeps unit tests'
exit 0
