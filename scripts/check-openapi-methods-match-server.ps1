param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-openapi-methods-match-server.ps1 - the contract's methods must be the methods the server allows (2026-12-12)
#
# Purpose: step 94 compares the contract's paths with the routes the server dispatches. The method is the other half of an
#   operation: the contract may document POST for a path while the server only allows GET and PUT, in which case a client
#   that follows the contract gets a 405 "方法不允许" at runtime. The reverse also matters: a method the server allows but
#   the contract does not document is an undocumented public operation.
#
#   The two sides use different shapes for the per-id routes: the contract writes "/api/muse/materials/{id}" while the
#   server answers them with a prefix branch (/api/muse/materials/ -> PUT, DELETE, POST). Both sides are normalised to the
#   resource path, exactly as in step 94, and the method sets are compared both ways.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-openapi-methods-match-server.ps1
# Exit: 0 = the documented methods and the allowed methods agree; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
if (-not (Test-Path -LiteralPath $contractPath -PathType Leaf)) { Write-Host 'FAILED: contracts/muse-openapi.yaml is missing'; exit 1 }
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MuseHttpServer.java is missing'; exit 1 }

function Get-ResourcePath {
    param([string]$Path)
    $normalised = '/' + $Path.TrimStart('/')
    $normalised = [regex]::Replace($normalised, '/\{[^}]+\}$', '')
    return $normalised.TrimEnd('/')
}

# Contract side: resource path -> documented methods.
$contractMethods = @{}
$inPaths = $false
$current = $null
foreach ($line in [System.IO.File]::ReadAllLines($contractPath)) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if (-not $inPaths) { continue }
    if ($line -match '^\S') { break }
    if ($line -match '^  (?<path>/[^:]+):\s*$') {
        $current = Get-ResourcePath $Matches['path']
        if (-not $contractMethods.ContainsKey($current)) { $contractMethods[$current] = @() }
        continue
    }
    if ($null -eq $current) { continue }
    if ($line -match '^    (?<method>get|post|put|delete|patch):\s*$') {
        $contractMethods[$current] += $Matches['method'].ToUpperInvariant()
    }
}
foreach ($key in @($contractMethods.Keys)) { $contractMethods[$key] = @($contractMethods[$key] | Sort-Object -Unique) }
if ($contractMethods.Count -eq 0) {
    $problems += 'no contract operation could be discovered (the discovery pattern may have broken)'
}

# Server side: resource path -> allowed methods (exact map entries plus the prefix branches).
$server = [System.IO.File]::ReadAllText($serverPath)
$serverMethods = @{}
foreach ($match in [regex]::Matches($server, 'Map\.entry\("(?<path>[^"]*)",\s*Set\.of\((?<methods>[^)]*)\)')) {
    $path = Get-ResourcePath $match.Groups['path'].Value
    if (-not $serverMethods.ContainsKey($path)) { $serverMethods[$path] = @() }
    foreach ($verb in [regex]::Matches($match.Groups['methods'].Value, '"(?<verb>[A-Z]+)"')) {
        $serverMethods[$path] += $verb.Groups['verb'].Value
    }
}
foreach ($match in [regex]::Matches($server, 'path\.startsWith\("(?<prefix>/?api/muse/[^"]*)"\)\)\s*return\s*Set\.of\((?<methods>[^)]*)\)')) {
    $path = Get-ResourcePath $match.Groups['prefix'].Value
    if (-not $serverMethods.ContainsKey($path)) { $serverMethods[$path] = @() }
    foreach ($verb in [regex]::Matches($match.Groups['methods'].Value, '"(?<verb>[A-Z]+)"')) {
        $serverMethods[$path] += $verb.Groups['verb'].Value
    }
}
# The health endpoint answers GET and is declared outside /api/muse/.
if ($server -match '"/health"\.equals\(path\)') {
    if (-not $serverMethods.ContainsKey('/health')) { $serverMethods['/health'] = @() }
    $serverMethods['/health'] += 'GET'
}
foreach ($key in @($serverMethods.Keys)) { $serverMethods[$key] = @($serverMethods[$key] | Sort-Object -Unique) }
if ($serverMethods.Count -eq 0) {
    $problems += 'no server method set could be discovered (the discovery pattern may have broken)'
}

foreach ($path in @($contractMethods.Keys | Sort-Object)) {
    if (-not $serverMethods.ContainsKey($path)) { continue }
    $documented = $contractMethods[$path]
    $allowed = $serverMethods[$path]
    foreach ($method in $documented) {
        if ($allowed -notcontains $method) {
            $problems += ('the contract documents ' + $method + ' ' + $path + ' but the server allows only ' + (($allowed | Sort-Object) -join '/'))
        }
    }
    foreach ($method in $allowed) {
        if ($documented -notcontains $method) {
            $problems += ('the server allows ' + $method + ' ' + $path + ' but the contract does not document it')
        }
    }
}

Write-Host ('openapi method check: ' + $contractMethods.Count + ' documented resource(s) compared with ' + $serverMethods.Count + ' routed resource(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' contract/server method difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: allow the documented method on the server, or document (or remove) the undocumented one.'
    exit 1
}
Write-Host 'OK: the documented methods and the allowed methods agree'
exit 0
