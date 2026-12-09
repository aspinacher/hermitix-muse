param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-openapi-endpoint-coverage.ps1 - OpenAPI contract and server routes must agree BOTH ways (2026-12-10)
#
# Purpose: contracts/muse-openapi.yaml is the only contract an API consumer has. Nothing ever checked
#   that every endpoint declared there is actually implemented by the Netty server, nor that every
#   route the server exposes is declared in the contract. The existing check-contract-uniqueness.ps1
#   only compares the UNIQUENESS wording of the contract with the migration constraints, so an
#   endpoint could be documented but unimplemented (the consumer gets a 404) or implemented but
#   undocumented (the consumer never learns it exists) without any gate noticing.
#
# Both directions are enforced:
#   contract -> server : every (method, path) in the contract must be routed by the server;
#   server -> contract : every (method, path) the server routes must be declared in the contract.
#   Path templates are compared after normalising {id}-style parameters to {param}.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-openapi-endpoint-coverage.ps1
# Exit: 0 = contract and server agree; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
foreach ($required in @($contractPath, $serverPath)) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf)) { throw ('required file missing: ' + $required) }
}

function Normalize-Path {
    param([string]$Path)
    return ($Path -replace '\{[^}]+\}', '{param}')
}

# --- contract side ---------------------------------------------------------------------
$contractText = [System.IO.File]::ReadAllText($contractPath)
$contract = New-Object System.Collections.Generic.HashSet[string]
$inPaths = $false
$currentPath = ''
foreach ($line in ($contractText -split "`n")) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if ($inPaths -and $line -match '^\S') { break }
    if (-not $inPaths) { continue }
    if ($line -match '^  (/[^:]*):\s*$') { $currentPath = $Matches[1]; continue }
    if ($line -match '^    (get|post|put|delete|patch):\s*$') {
        $contract.Add(($Matches[1].ToUpper() + ' ' + (Normalize-Path $currentPath))) | Out-Null
    }
}

# --- server side -----------------------------------------------------------------------
$serverText = [System.IO.File]::ReadAllText($serverPath)
$server = New-Object System.Collections.Generic.HashSet[string]

# The method allow-list table: if (path.startsWith("/api/muse/projects/")) return Set.of("PUT", "POST");
# Branches that start with a path prefix and NO method check rely on this table for the method set.
$allowedByPrefix = @{}
foreach ($match in [regex]::Matches($serverText, 'path\.startsWith\("([^"]+)"\)\)\s*return\s+Set\.of\(([^)]+)\)')) {
    $methods = @([regex]::Matches($match.Groups[2].Value, '"(GET|POST|PUT|DELETE|PATCH)"') | ForEach-Object { $_.Groups[1].Value })
    $allowedByPrefix[$match.Groups[1].Value] = $methods
}

# Parse branch-by-branch instead of matching one canonical shape: the server writes routes in three
# different styles, and a single-shape regex silently missed them (10 false mismatches in a row):
#   1. "GET".equals(method) && "/api/muse/categories".equals(path)      (single line, no braces)
#   2. ("PUT".equals(method) || "DELETE".equals(method)) && path.startsWith("...")
#   3. if (path.startsWith("/api/muse/projects/")) { ... }   <- method set comes from the table above
# The condition is extracted with a BRACKET-BALANCED scan, because a regex cannot tell where a
# condition with nested parentheses ends.
$scanIndex = 0
while ($true) {
    $ifIndex = $serverText.IndexOf('if', $scanIndex)
    if ($ifIndex -lt 0) { break }
    $scanIndex = $ifIndex + 2
    $open = $serverText.IndexOf('(', $scanIndex)
    if ($open -lt 0) { break }
    # Find the matching closing parenthesis, ignoring parentheses inside string literals.
    $depth = 0
    $inString = $false
    $close = -1
    for ($i = $open; $i -lt $serverText.Length; $i++) {
        $ch = $serverText[$i]
        if ($inString) {
            if ($ch -eq [char]92) { $i++; continue }
            if ($ch -eq [char]34) { $inString = $false }
            continue
        }
        if ($ch -eq [char]34) { $inString = $true; continue }
        if ($ch -eq '(') { $depth++ }
        elseif ($ch -eq ')') {
            $depth--
            if ($depth -eq 0) { $close = $i; break }
        }
    }
    if ($close -lt 0) { continue }
    $scanIndex = $close + 1
    $condition = $serverText.Substring($open + 1, $close - $open - 1)
    if ($condition -notmatch 'method' -and $condition -notmatch 'path') { continue }
    $methods = @([regex]::Matches($condition, '"(GET|POST|PUT|DELETE|PATCH)"\.equals\(method\)') | ForEach-Object { $_.Groups[1].Value })
    $prefix = [regex]::Match($condition, 'path\.startsWith\("([^"]+)"\)').Groups[1].Value
    $exact = [regex]::Match($condition, '"(/[^"]+)"\.equals\(path\)').Groups[1].Value
    if (-not $prefix -and -not $exact) { continue }
    if ($methods.Count -eq 0 -and $prefix -and $allowedByPrefix.ContainsKey($prefix)) {
        $methods = @($allowedByPrefix[$prefix])
    }
    if ($methods.Count -eq 0) { continue }
    $template = if ($prefix) { Normalize-Path ($prefix + '{id}') } else { Normalize-Path $exact }
    foreach ($method in $methods) { $server.Add(($method + ' ' + $template)) | Out-Null }
}

$problems = @()
foreach ($endpoint in $contract) {
    if (-not $server.Contains($endpoint)) { $problems += ('contract declares an endpoint the server does not route: ' + $endpoint) }
}
foreach ($endpoint in $server) {
    if (-not $contract.Contains($endpoint)) { $problems += ('server routes an endpoint the contract does not declare: ' + $endpoint) }
}

Write-Host ('openapi endpoint coverage check: ' + $contract.Count + ' contract endpoint(s) vs ' + $server.Count + ' server route(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' endpoint mismatch(es) between the contract and the server')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: implement the missing route, or correct the contract (and keep the other direction clean too).'
    exit 1
}
Write-Host 'OK: the OpenAPI contract and the server routes agree in both directions'
exit 0
