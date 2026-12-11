param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-query-parameter-contract.ps1 - query parameter names and defaults must match (2026-12-11)
#
# Purpose: after the path, field, envelope, status-code and copy layers had been cross-checked, the QUERY
#   PARAMETER layer was still unverified. The contract declares each query parameter with its name and often a
#   default (sort=recent, page=1, size=0, limit=20, favoriteOnly=false), while the server reads them through a
#   small helper: parameter(query, "name", fallback) in MuseHttpServer, which returns the fallback when the
#   parameter is absent. If a default in the contract differs from the server fallback, a client generated from
#   the contract sends a different implicit value than the server would have used -- a silent behaviour drift
#   that no endpoint or field check can see.
#
#   The comparison is bidirectional on names (the contract may not declare a parameter the server reads, and the
#   server may not read a parameter the contract declares) and one-way on defaults (a parameter without a
#   declared default has no fallback to compare, and a fallback of null/empty means "not supplied", which is
#   consistent with a parameter declared without a default).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-query-parameter-contract.ps1
# Exit: 0 = names and defaults agree; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Get-ServerParameters {
    $map = @{}
    foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
        $text = [System.IO.File]::ReadAllText($file.FullName)
        foreach ($match in [regex]::Matches($text, 'parameter\(query,\s*"(?<n>[A-Za-z0-9_]+)"\s*(?:,\s*(?<fb>[^)]*?))?\)')) {
            $name = $match.Groups['n'].Value
            $fallback = $match.Groups['fb'].Value.Trim()
            if ($fallback -match '^"(?<v>[^"]*)"$') { $fallback = $Matches['v'] }
            elseif ($fallback -eq 'null') { $fallback = '' }
            if (-not $map.ContainsKey($name)) { $map[$name] = $fallback }
        }
    }
    return $map
}

function Get-ContractParameters {
    $map = @{}
    foreach ($line in [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))) {
        $match = [regex]::Match($line, '- \{ name: (?<n>[A-Za-z0-9_]+), in: (?<in>query|path|header),')
        if (-not $match.Success) { continue }
        $name = $match.Groups['n'].Value
        $where = $match.Groups['in'].Value
        $default = ''
        $hasDefault = $false
        if ($line -match 'default: (?<d>[^,}]+)') { $default = $Matches['d'].Trim(); $hasDefault = $true }
        if (-not $map.ContainsKey($name)) { $map[$name] = @{ Where = $where; Default = $default; HasDefault = $hasDefault } }
    }
    return $map
}

$server = Get-ServerParameters
$contract = Get-ContractParameters

$serverNames = @($server.Keys | Sort-Object)
$contractQueryNames = @($contract.Keys | Where-Object { $contract[$_].Where -eq 'query' } | Sort-Object)

foreach ($name in $serverNames) {
    if ($contractQueryNames -notcontains $name) {
        $problems += ('the server reads the query parameter ' + $name + ' but the contract declares no such parameter')
    }
}
foreach ($name in $contractQueryNames) {
    if ($serverNames -notcontains $name) {
        $problems += ('the contract declares the query parameter ' + $name + ' but the server never reads it')
    }
}
foreach ($name in $contractQueryNames) {
    if ($serverNames -notcontains $name) { continue }
    if (-not $contract[$name].HasDefault) { continue }
    $expected = $contract[$name].Default
    $actual = $server[$name]
    if ($expected -ne $actual) {
        $problems += ('the query parameter ' + $name + ' defaults to ' + $actual + ' on the server but the contract declares ' + $expected)
    }
}

Write-Host ('query parameter contract check: server=[' + ($serverNames -join ',') + '] contract=[' + ($contractQueryNames -join ',') + ']')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' query parameter mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: align the parameter names and the declared defaults with the server fallback values.'
    exit 1
}
Write-Host 'OK: the query parameter names and defaults match the server'
exit 0
