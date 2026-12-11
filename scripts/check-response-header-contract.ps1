param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-response-header-contract.ps1 - response headers must be declared and actually used (2026-12-11)
#
# Purpose: the server repeats the trace id in an X-Trace-Id response header on every response, next to the
#   traceId field inside the envelope body. The header matters when the body is NOT a parseable envelope (a
#   gateway error page, a truncated body): the body carries no trace id then, while the header still does.
#   A 2026-12-11 audit found the contract never declared that header and the Rust client never read it, so
#   the client reported "服务返回异常（HTTP 502）…" with no diagnosis key at all.
#   Now: the contract header states the convention and the three error responses declare it explicitly; the
#   client falls back to the header when the envelope body has no traceId.
#
#   This check keeps all three sides aligned:
#     (a) every custom response header the server sets must be mentioned in the contract;
#     (b) every response header the contract declares must be set by the server;
#     (c) the client must read the header (otherwise the contract promises something nobody uses).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-response-header-contract.ps1
# Exit: 0 = the response headers are declared, set and consumed; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$contractText = [System.IO.File]::ReadAllText((Join-Path $root 'contracts\muse-openapi.yaml'))

# The standard hop-by-hop/body headers are not part of the contract surface.
$standardHeaders = @('Content-Type', 'Content-Length', 'Connection', 'Date', 'Server', 'Transfer-Encoding')

$serverHeaders = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -match 'headers\(\)\.set\("(?<h>[A-Za-z0-9-]+)"') {
            $name = $Matches['h']
            if ($standardHeaders -contains $name) { continue }
            if ($serverHeaders -notcontains $name) { $serverHeaders += $name }
        }
    }
}

$contractHeaders = @()
foreach ($match in [regex]::Matches($contractText, '(?m)^\s{6,8}(?<h>X-[A-Za-z0-9-]+):')) {
    $name = $match.Groups['h'].Value
    if ($contractHeaders -notcontains $name) { $contractHeaders += $name }
}

foreach ($name in $serverHeaders) {
    if ($contractHeaders -notcontains $name -and -not $contractText.Contains($name)) {
        $problems += ('the server sets the response header ' + $name + ' but the contract never mentions it')
    }
}
foreach ($name in $contractHeaders) {
    if ($serverHeaders -notcontains $name) {
        $problems += ('the contract declares the response header ' + $name + ' but the server never sets it')
    }
}

$clientText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-client\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
foreach ($name in $contractHeaders) {
    $lower = $name.ToLowerInvariant()
    if (-not $clientText.Contains($lower)) {
        $problems += ('the contract declares the response header ' + $name + ' but the client never reads it')
    }
}

Write-Host ('response header contract check: server=[' + ($serverHeaders -join ',') + '] contract=[' + ($contractHeaders -join ',') + ']')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' response header mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: declare every custom response header in the contract, set it on the server and read it in the client.'
    exit 1
}
Write-Host 'OK: the custom response headers are declared, set by the server and read by the client'
exit 0
