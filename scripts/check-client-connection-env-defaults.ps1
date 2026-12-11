param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-connection-env-defaults.ps1 - the desktop client must read the connection env vars (2026-12-12)
#
# Purpose: the CLI reads MUSE_SERVER_URL / MUSE_TOKEN (cli.rs) so a deployment can point every client at the same
#   service without editing a profile. The desktop client hard-coded its defaults (http://127.0.0.1:18765 and the
#   development token), so the user had to retype the address and token on every launch -- and a desktop-only
#   deployment could not reuse the same environment as the CLI.
#
#   This check requires the desktop client to read both variables for its initial values. It does not require the
#   fields to be read-only: the environment only supplies the starting value, the user may still change it.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-connection-env-defaults.ps1
# Exit: 0 = both connection defaults can come from the environment; 1 = N missing reads listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$desktopText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $desktopText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$cliText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter '*.rs')) {
    $cliText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}

# The CLI is the reference: it reads both variables.
foreach ($name in @('MUSE_SERVER_URL', 'MUSE_TOKEN')) {
    if ($cliText -notmatch [regex]::Escape($name)) {
        $problems += ('the CLI no longer reads ' + $name + ' (the reference behaviour is gone)')
    }
    if ($desktopText -notmatch [regex]::Escape($name)) {
        $problems += ('the desktop client does not read ' + $name + ' for its connection defaults')
    }
}

Write-Host 'client connection env defaults check: desktop and CLI connection variables compared'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' connection environment problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: read the environment variable for the initial value; keep the field editable.'
    exit 1
}
Write-Host 'OK: the desktop client reads MUSE_SERVER_URL and MUSE_TOKEN for its initial connection values'
exit 0
