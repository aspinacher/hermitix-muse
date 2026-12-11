param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-http-status-code-contract.ps1 - the contract and the server must agree on HTTP status codes (2026-12-11)
#
# Purpose: the path layer of the contract was cross-checked (endpoints, server routes, tests, client calls),
#   and the field layer plus the response envelope were checked as well, but the STATUS CODE layer had never
#   been compared. A status code that the server returns but the contract does not declare leaves a client
#   without a documented branch; a status code the contract declares but the server never produces leaves a
#   client writing code for a response that cannot happen.
#
#   Finding the server side needs THREE production patterns, which is the trap this check encodes:
#     * throw new HttpError(404, "...")      -- route/auth/validation errors (401, 404, 405, 400)
#     * failure(400) / failure(500)           -- the envelope helpers
#     * writer.write(ctx, 413, "...")       -- the payload-too-large path (413 has an envelope body on
#                                               purpose, because Netty's own 413 has no body and the client
#                                               could not parse it)
#   A first audit that only looked for failure(NNN) found just 200/400/500 and would have reported 401/404/405
#   as "declared in the contract but never produced" -- a false positive caused by an incomplete probe.
#
#   The comparison is bidirectional: the server status codes and the contract status codes must be the same set.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-http-status-code-contract.ps1
# Exit: 0 = both sides declare the same status codes; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Get-ServerStatusCodes {
    $codes = @()
    foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
        $text = [System.IO.File]::ReadAllText($file.FullName)
        foreach ($match in [regex]::Matches($text, 'HttpError\((\d{3})')) { $codes += [int]$match.Groups[1].Value }
        foreach ($match in [regex]::Matches($text, 'failure\((\d{3})')) { $codes += [int]$match.Groups[1].Value }
        foreach ($match in [regex]::Matches($text, 'writer\.write\([^,]+,\s*(\d{3})')) { $codes += [int]$match.Groups[1].Value }
        foreach ($match in [regex]::Matches($text, 'ApiResponse\((\d{3})')) { $codes += [int]$match.Groups[1].Value }
    }
    return @($codes | Sort-Object -Unique)
}

function Get-ContractStatusCodes {
    $codes = @()
    foreach ($line in [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))) {
        if ($line -match '^\s+"(\d{3})":') { $codes += $Matches[1] }
    }
    return @($codes | Sort-Object -Unique)
}

$server = @(Get-ServerStatusCodes | ForEach-Object { $_.ToString() })
$contract = @(Get-ContractStatusCodes)

if ($server.Count -eq 0) {
    $problems += 'could not read any server status code (the three production patterns were not found)'
} else {
    foreach ($code in $server) {
        if ($contract -notcontains $code) { $problems += ('the server can return ' + $code + ' but the contract declares no such status code') }
    }
}
if ($contract.Count -eq 0) {
    $problems += 'could not read any status code from the contract'
} else {
    foreach ($code in $contract) {
        if ($server -notcontains $code) { $problems += ('the contract declares ' + $code + ' but the server never produces it') }
    }
}

Write-Host ('http status code contract check: server=[' + ($server -join ',') + '] contract=[' + ($contract -join ',') + ']')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' status code mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: declare every status code the server can return in the contract, and drop the ones it never returns.'
    exit 1
}
Write-Host 'OK: the contract and the server declare the same HTTP status codes'
exit 0
