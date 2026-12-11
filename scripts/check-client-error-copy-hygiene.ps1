param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-error-copy-hygiene.ps1 - client and CLI must not paste library errors into user-facing copy (2026-12-11)
#
# Purpose: the desktop client shows the client error through its Display implementation (format!("...{error}")),
#   and the CLI builds its own message from the error source. Both used to embed the underlying library text:
#     * a reqwest error reads like "error sending request for url (http://127.0.0.1:18765/...): error trying to
#       connect: tcp connect error: Connection refused (os error 111)" -- a network stack, not an explanation;
#     * a serde error reads like "expected value at line 1 column 1" -- parser internals.
#   Neither tells the user what to do. The project already has the right shape: the message says what happened,
#   the suggestion says what to do next, and the trace id is the diagnostic key. Both sides now keep that shape:
#   the client Display text is readable, and the CLI maps Http/Json to a readable message plus its existing
#   suggestion (the library source stays available through the error source for logs).
#
#   This check keeps it that way:
#     (a) the client error enum must not interpolate the wrapped library error into its Display text;
#     (b) the CLI error mapping must not interpolate the library source into the user-facing message.
#   The server's own business message (MuseClientError::Api) is exempt: that text is written by this project
#   in Chinese and is meant for the user.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-error-copy-hygiene.ps1
# Exit: 0 = no user-facing copy embeds a library error; 1 = N occurrences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$clientFile = Get-ChildItem (Join-Path $root 'crates\muse-client\src') -Recurse -File -Filter 'lib.rs' | Select-Object -First 1
if ($null -eq $clientFile) {
    $problems += 'the client source (crates/muse-client/src/lib.rs) was not found'
} else {
    $lines = [System.IO.File]::ReadAllLines($clientFile.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -notmatch '#\[error\(') { continue }
        $display = $lines[$i]
        $variant = ''
        for ($j = $i + 1; $j -lt [Math]::Min($i + 4, $lines.Length); $j++) {
            if ($lines[$j] -match '(Http|Json)\(') { $variant = $Matches[1]; break }
        }
        if ($variant -eq '') { continue }
        if ($display -match '\{0\}') {
            $problems += ($clientFile.Name + ':' + ($i + 1) + ' the ' + $variant + ' error interpolates the library error into its Display text: ' + $display.Trim())
        }
    }
}

$cliFile = Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter 'commands.rs' | Select-Object -First 1
if ($null -eq $cliFile) {
    $problems += 'the CLI source (crates/muse-cli/src/commands.rs) was not found'
} else {
    $lines = [System.IO.File]::ReadAllLines($cliFile.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -notmatch '网络请求失败|响应解析失败') { continue }
        if ($lines[$i] -match '\{source\}') {
            $problems += ($cliFile.Name + ':' + ($i + 1) + ' the CLI user-facing message embeds the library source: ' + $lines[$i].Trim())
        }
    }
}

Write-Host ('client error copy hygiene check: client Display texts and CLI messages inspected for embedded library errors')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' embedded-library-error occurrence(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the message readable, put the action in the suggestion and keep the library error in the source.'
    exit 1
}
Write-Host 'OK: client and CLI user-facing messages never embed a library error'
exit 0
