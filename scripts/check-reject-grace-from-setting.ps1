param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-reject-grace-from-setting.ps1 - the oversized-request close grace must come from muse_setting (2026-12-11)
#
# Purpose: when the server rejects an oversized request body it cannot close the connection immediately: the
#   client is still uploading, the socket receive buffer still holds unread bytes, and close() therefore sends
#   RST -- the client then fails while reading the response headers and never sees the 413 envelope.
#   The fix is a short grace period before closing. That grace period was first written as a Java constant
#   (REJECT_CLOSE_GRACE_MILLIS = 250), which repeats the hard-coded-threshold mistake the project already fixed
#   for other limits (V16 comment: two copies of a limit drift and a database change cannot take effect).
#
#   The grace period is now a muse_setting key (http.reject.close.grace.millis, V17), read by
#   MuseServerApplication and passed into MuseHttpServer. This check keeps all three sides aligned:
#     (a) the setting key exists in a migration (so a fresh or upgraded database has it);
#     (b) the server reads the key through settingInt (not a constant);
#     (c) no hard-coded grace constant remains in the server sources.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-reject-grace-from-setting.ps1
# Exit: 0 = the grace period is a database setting end to end; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()
$key = 'http.reject.close.grace.millis'

$migrationHit = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\resources\db\migration') -File -Filter '*.sql')) {
    if ([System.IO.File]::ReadAllText($file.FullName).Contains($key)) { $migrationHit += $file.Name }
}
if ($migrationHit.Count -eq 0) {
    $problems += ('no migration registers the setting ' + $key + ' (a fresh database would fail to start)')
}

$serverText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $serverText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
if ($serverText -notmatch ('settingInt\(\s*"' + [regex]::Escape($key) + '"\s*\)')) {
    $problems += ('the server does not read the setting ' + $key + ' through settingInt')
}
if ($serverText -match 'REJECT_CLOSE_GRACE_MILLIS') {
    $problems += 'the server still declares a hard-coded REJECT_CLOSE_GRACE_MILLIS constant'
}

Write-Host ('reject grace setting check: setting key registered in ' + ($migrationHit -join ',') + '; server reads it via settingInt')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' reject grace problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: register the key in a migration, read it with settingInt, and drop the hard-coded constant.'
    exit 1
}
Write-Host 'OK: the oversized-request close grace period comes from muse_setting end to end'
exit 0
