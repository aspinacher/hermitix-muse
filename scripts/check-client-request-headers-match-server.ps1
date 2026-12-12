param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-request-headers-match-server.ps1 - the request headers must match on both ends (2026-12-12)
#
# Purpose: a request header whose name differs between the client and the server fails silently. If the client sends
#   "X-Auth-Token" while the server reads "Authorization", every request is rejected with 401 and the message points at
#   the token rather than at the header name. The other direction (the server reads a header the client never sends) has the
#   same shape: the feature simply never activates.
#
#   Header names are compared case-insensitively, because HTTP header names are case-insensitive by definition
#   (the client reads "x-trace-id" while the server writes "X-Trace-Id").
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-request-headers-match-server.ps1
# Exit: 0 = the request header names agree; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# Client side: request headers the client sets on outgoing calls.
$clientText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-client\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$clientHeaders = @()
# The client sets request headers as builder.header(reqwest::header::AUTHORIZATION, value) and, for string
# headers, as .header("Name", value). Both shapes are collected; the namespace prefix is stripped.
foreach ($match in [regex]::Matches($clientText, '\.header\(\s*(?:[a-z_][a-z0-9_]*::)*(?<name>[A-Z][A-Z_]+)\s*,')) {
    $clientHeaders += $match.Groups['name'].Value
}
foreach ($match in [regex]::Matches($clientText, '\.header\(\s*"(?<name>[A-Za-z][A-Za-z0-9-]+)"')) {
    $clientHeaders += $match.Groups['name'].Value
}
$clientHeaders = @($clientHeaders | ForEach-Object { $_.ToLowerInvariant() } | Sort-Object -Unique)
if ($clientHeaders.Count -eq 0) {
    $problems += 'no client request header could be discovered (the discovery pattern may have broken)'
}

# Server side: request headers the server reads from the incoming request.
$serverHeaders = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, 'request\.headers\(\)\.get\(\s*(?:HttpHeaderNames\.)?(?<name>[A-Za-z][A-Za-z0-9_]*)')) {
        $name = $match.Groups['name'].Value
        # HttpHeaderNames constants are upper-case identifiers; map the well-known ones to their wire names.
        switch ($name) {
            'AUTHORIZATION' { $name = 'authorization' }
            'CONTENT_TYPE' { $name = 'content-type' }
            'CONTENT_LENGTH' { $name = 'content-length' }
            'HOST' { $name = 'host' }
            default { $name = $name.ToLowerInvariant() }
        }
        $serverHeaders += $name
    }
    foreach ($match in [regex]::Matches($text, 'request\.headers\(\)\.get\(\s*"(?<name>[A-Za-z][A-Za-z0-9-]+)"')) {
        $serverHeaders += $match.Groups['name'].Value.ToLowerInvariant()
    }
}
$serverHeaders = @($serverHeaders | Sort-Object -Unique)
if ($serverHeaders.Count -eq 0) {
    $problems += 'no server request header could be discovered (the discovery pattern may have broken)'
}

foreach ($name in $clientHeaders) {
    if ($serverHeaders -notcontains $name) {
        $problems += ('the client sends the request header ' + $name + ' but the server never reads that name (the request would be rejected)')
    }
}
foreach ($name in $serverHeaders) {
    if ($clientHeaders -notcontains $name) {
        $problems += ('the server reads the request header ' + $name + ' but the client never sends that name (the feature would never activate)')
    }
}

Write-Host ('client request header check: ' + $clientHeaders.Count + ' client header(s) compared with ' + $serverHeaders.Count + ' server header(s) (case-insensitive)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' request header name difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: use the same header name on both ends (header names are case-insensitive).'
    exit 1
}
Write-Host 'OK: the request header names agree on both ends'
exit 0
