param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-openapi-paths-match-server-routes.ps1 - the OpenAPI paths must be the paths the server routes (2026-12-12)
#
# Purpose: step 57 checks the OpenAPI document against itself (fields, required markers, status codes, parameter names).
#   What it does not check is whether the document still describes the running server: a path can be documented and
#   never routed (the client gets a 404 at runtime), or routed and never documented (an undocumented public surface).
#   The contract is the document other teams build against, so a drifted path is a real defect either way.
#
#   The two sides use different shapes for the same route: the contract writes "/api/muse/materials/{id}" while the
#   server dispatches the per-id routes with a prefix branch (path.startsWith("/api/muse/materials/")). Both sides are
#   normalised to the resource path so they can be compared:
#     * contract "/api/muse/x/{id}"  -> resource "/api/muse/x" (the per-id form is served by the prefix branch);
#     * server prefix "/api/muse/x/"  -> resource "/api/muse/x".
#   The generic guard "/api/muse/" is not a route and is ignored.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-openapi-paths-match-server-routes.ps1
# Exit: 0 = the documented paths and the routed paths agree; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
if (-not (Test-Path -LiteralPath $contractPath -PathType Leaf)) { Write-Host 'FAILED: contracts/muse-openapi.yaml is missing'; exit 1 }
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MuseHttpServer.java is missing'; exit 1 }

# Contract side: the path items under "paths:".
$contractResources = @()
$inPaths = $false
foreach ($line in [System.IO.File]::ReadAllLines($contractPath)) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if (-not $inPaths) { continue }
    if ($line -match '^\S') { break }
    if ($line -match '^  (?<path>/[^:]+):') {
        $path = $Matches['path'].Trim()
        # A per-id path item is served by the prefix branch for its resource.
        $path = [regex]::Replace($path, '/\{[^}]+\}$', '')
        $contractResources += $path
    }
}
$contractResources = @($contractResources | Sort-Object -Unique)
if ($contractResources.Count -eq 0) {
    $problems += 'no contract path could be discovered (the discovery pattern may have broken)'
}

# Server side: exact routes plus the prefix branches that serve the per-id routes.
$server = [System.IO.File]::ReadAllText($serverPath)
$serverResources = @()
foreach ($match in [regex]::Matches($server, '"/(?<path>/?api/muse/[^"]*)"\.equals\(path\)')) {
    $serverResources += '/' + $match.Groups['path'].Value.TrimStart('/')
}
foreach ($match in [regex]::Matches($server, 'path\.startsWith\("/(?<path>/?api/muse/[^"]*)"\)')) {
    $prefix = $match.Groups['path'].Value
    if ($prefix -eq '/api/muse/' -or $prefix -eq 'api/muse/') { continue }
    $serverResources += $prefix.TrimEnd('/')
}
# The exact routes are also declared in the EXACT_API_METHODS map (Map.entry("/api/muse/draws", ...)), which the
# dispatch code consults; those entries are routes too.
foreach ($match in [regex]::Matches($server, 'Map\.entry\("(?<path>/?api/muse/[^"]*)"')) {
    $serverResources += '/' + $match.Groups['path'].Value.TrimStart('/')
}
# The health endpoint lives outside /api/muse/.
foreach ($match in [regex]::Matches($server, '"/(?<path>health)"\.equals\(path\)')) {
    $serverResources += '/' + $match.Groups['path'].Value
}
# Normalise every collected server path to a leading slash: the sources spell them differently (the dispatch code compares
# against "api/muse/..." without a slash in one place and with a slash in another).
$serverResources = @($serverResources | ForEach-Object { '/' + $_.TrimStart('/') } | Sort-Object -Unique)
if ($serverResources.Count -eq 0) {
    $problems += 'no server route could be discovered (the discovery pattern may have broken)'
}

foreach ($path in $contractResources) {
    if ($serverResources -notcontains $path) {
        $problems += ('the contract documents ' + $path + ' but the server routes no matching path')
    }
}
foreach ($path in $serverResources) {
    if ($contractResources -notcontains $path) {
        $problems += ('the server routes ' + $path + ' but the contract does not document it')
    }
}

Write-Host ('openapi path check: ' + $contractResources.Count + ' documented path(s) compared with ' + $serverResources.Count + ' routed resource(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' contract/server path difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: route the documented path, or document the routed one (and keep the contract in sync).'
    exit 1
}
Write-Host 'OK: the documented paths and the routed paths agree'
exit 0
