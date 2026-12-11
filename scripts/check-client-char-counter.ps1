param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-char-counter.ps1 - the live character counter for the description must exist (2026-12-12)
#
# Purpose: a GTK TextView has no max-length API, so the material description limit (material.summary.max.length /
#   material.summary.min.length) is enforced in the desktop client by a live counter below the text view plus a
#   submit-time check. The 2026-12-11 change added that counter, but nothing protected it: removing the counter would
#   silently take away the immediate feedback ("已输入 N 字（需 min～max 字）") and leave the user with only a server
#   rejection after submitting -- the exact experience the counter was introduced to remove.
#
#   This check requires, for every client that reads the description limits:
#     * a live counter label that mentions the current character count (已输入 / 字);
#     * a change handler that keeps it in sync (connect_changed on the text buffer);
#     * the counter text must quote the server limits rather than a literal range.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-char-counter.ps1
# Exit: 0 = the live counter exists and stays in sync; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$desktopText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $desktopText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}

$readsSummaryLimit = $desktopText -match 'settings\.get\("material\.summary\.(max|min)\.length"\)'
if (-not $readsSummaryLimit) {
    Write-Host 'client character counter check: the desktop client does not read the description limits (nothing to check)'
    Write-Host 'OK: no description limit is consumed by the client, so no counter is required'
    exit 0
}

if ($desktopText -notmatch '已输入') {
    $problems += 'the desktop client reads the description limits but shows no live character count (no 已输入 label)'
}
if ($desktopText -notmatch 'connect_changed') {
    $problems += 'the desktop client reads the description limits but never reacts to text changes (no connect_changed on the buffer)'
}
if ($desktopText -notmatch 'material_summary_(max|min)_length') {
    $problems += 'the description counter does not quote the server limits (no material_summary_max_length / material_summary_min_length)'
}

Write-Host 'client character counter check: live counter label, change handler and server limits verified'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' character counter problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the live counter next to the description text view, updated on every buffer change.'
    exit 1
}
Write-Host 'OK: the description field keeps a live character counter driven by the server limits'
exit 0
