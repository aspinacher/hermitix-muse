param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-query-params-match-server.ps1 - the query parameter names must match on both ends (2026-12-12)
#
# Purpose: a query parameter whose name differs on the two sides fails silently. The client sends "q=..." while the server
#   reads "keyword", or the server reads "favoriteOnly" while the client sends "favorite_only": the request succeeds, the
#   filter simply does not apply, and the user sees "the search found everything". No status code or error message points at
#   the mismatch, so it has to be caught statically.
#
#   Only names that appear in a URL are compared. A Rust function argument named "keyword" is not a query parameter name:
#   the client may well send it as "q", and the parameter name inside the code says nothing about the wire format.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-query-params-match-server.ps1
# Exit: 0 = the parameter names agree; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# Client side: parameter names written into a URL string. Two shapes exist:
#   * a whole URL literal: "/api/muse/draws?limit={}&favoriteOnly={}"  -> the names sit behind ? or &;
#   * a built query part: format!("q={}", value)                     -> the name sits in the literal without ? or &.
# Only names inside a string literal count, so a Rust assignment such as "let limit = 3;" is not mistaken for a parameter.
$clientText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-client\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$clientParams = @()
foreach ($literal in [regex]::Matches($clientText, '"(?<body>[^"\\]*(?:\\.[^"\\]*)*)"')) {
    $body = $literal.Groups['body'].Value
    foreach ($match in [regex]::Matches($body, '(?:[?&]|^)(?<name>[a-zA-Z][a-zA-Z0-9]*)=')) {
        $clientParams += $match.Groups['name'].Value
    }
}
$clientParams = @($clientParams | Sort-Object -Unique)
if ($clientParams.Count -eq 0) {
    $problems += 'no client query parameter could be discovered (the discovery pattern may have broken)'
}

# Server side: parameter names read from the query string.
$serverParams = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, 'parameter\(query,\s*"(?<name>[a-zA-Z][a-zA-Z0-9]*)"')) {
        $serverParams += $match.Groups['name'].Value
    }
}
$serverParams = @($serverParams | Sort-Object -Unique)
if ($serverParams.Count -eq 0) {
    $problems += 'no server query parameter could be discovered (the discovery pattern may have broken)'
}

foreach ($name in $clientParams) {
    if ($serverParams -notcontains $name) {
        $problems += ('the client sends the query parameter ' + $name + ' but the server never reads that name (the filter would be ignored)')
    }
}
foreach ($name in $serverParams) {
    if ($clientParams -notcontains $name) {
        $problems += ('the server reads the query parameter ' + $name + ' but the client never sends that name (the filter would never apply)')
    }
}

Write-Host ('client query parameter check: ' + $clientParams.Count + ' client parameter(s) compared with ' + $serverParams.Count + ' server parameter(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' query parameter name difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: use the same parameter name on both ends.'
    exit 1
}
Write-Host 'OK: the query parameter names agree on both ends'
exit 0
