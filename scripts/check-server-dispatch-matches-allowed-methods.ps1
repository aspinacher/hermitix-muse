param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-server-dispatch-matches-allowed-methods.ps1 - the server's two method lists must agree (2026-12-12)
#
# Purpose: the server states which methods a path allows in two places: EXACT_API_METHODS (and the prefix branches in
#   allowedMethods), which answer "405 方法不允许", and the dispatch chain in route(), which actually handles the request.
#   If the two lists drift apart, the failure is confusing:
#     * a method the server allows but never handles -> the request passes the 405 check and then falls through to 404;
#     * a method the server handles but does not allow -> the request is rejected with 405 even though the handler exists
#       (a dead route).
#   Neither is caught by the contract checks (steps 94-96 compare the contract with the server), because the contract can be
#   perfectly consistent with the allowed list while the dispatch chain is missing a branch.
#
#   Both sides are normalised to "METHOD /api/muse/resource" for a collection route and "METHOD /api/muse/resource/*" for a
#   per-id route, then compared in both directions.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-server-dispatch-matches-allowed-methods.ps1
# Exit: 0 = the allowed methods and the dispatch branches agree; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MuseHttpServer.java is missing'; exit 1 }
$lines = [System.IO.File]::ReadAllLines($serverPath)
$server = [System.IO.File]::ReadAllText($serverPath)

function Get-CollectionPath {
    param([string]$Path)
    return ('/' + $Path.TrimStart('/')).TrimEnd('/')
}

# Declared side: the exact-path map plus the prefix branches that answer 405.
$declared = @()
foreach ($match in [regex]::Matches($server, 'Map\.entry\("(?<path>[^"]*)",\s*Set\.of\((?<methods>[^)]*)\)')) {
    $path = Get-CollectionPath $match.Groups['path'].Value
    foreach ($verb in [regex]::Matches($match.Groups['methods'].Value, '"(?<verb>[A-Z]+)"')) {
        $declared += ($verb.Groups['verb'].Value + ' ' + $path)
    }
}
foreach ($line in $lines) {
    if ($line -notmatch 'return\s+Set\.of\(') { continue }
    $prefixMatch = [regex]::Match($line, 'path\.startsWith\("(?<prefix>/?api/muse/[^"]*)"\)')
    if (-not $prefixMatch.Success) { continue }
    $prefix = Get-CollectionPath $prefixMatch.Groups['prefix'].Value
    foreach ($verb in [regex]::Matches($line, '"(?<verb>[A-Z]+)"')) {
        $declared += ($verb.Groups['verb'].Value + ' ' + $prefix + '/*')
    }
}
$declared = @($declared | Sort-Object -Unique)
if ($declared.Count -eq 0) {
    $problems += 'no allowed-method declaration could be discovered (the discovery pattern may have broken)'
}

# Dispatch side: the branches that actually handle a request. Two shapes exist:
#   * a one-line branch: if ("GET".equals(method) && "/api/muse/x".equals(path)) { ... }
#   * a prefix block:  if (path.startsWith("/api/muse/x/")) { ... if ("PUT".equals(method)) { ... } ... }
#     The method checks live inside the block, so the block is read as a unit: every method mentioned between the
#     "if (path.startsWith(" line and the closing brace of that block belongs to that prefix.
$dispatch = @()
foreach ($line in $lines) {
    $methods = @()
    foreach ($match in [regex]::Matches($line, '"(?<verb>GET|POST|PUT|DELETE|PATCH)"\.equals\(method\)')) {
        $methods += $match.Groups['verb'].Value
    }
    $paths = @()
    foreach ($match in [regex]::Matches($line, '"(?<path>/api/muse/[^"]*)"\.equals\(path\)')) {
        $paths += Get-CollectionPath $match.Groups['path'].Value
    }
    $prefix = $null
    foreach ($match in [regex]::Matches($line, 'path\.startsWith\("(?<path>/api/muse/[^"]*)"\)')) {
        $prefix = Get-CollectionPath $match.Groups['path'].Value
    }
    if ($paths.Count -gt 0) {
        foreach ($method in $methods) {
            foreach ($path in $paths) { $dispatch += ($method + ' ' + $path) }
        }
        continue
    }
    if ($null -eq $prefix) { continue }
    if ($methods.Count -gt 0) {
        foreach ($method in $methods) { $dispatch += ($method + ' ' + $prefix + '/*') }
        continue
    }
    # A prefix block whose method checks are on later lines: read the block body by brace depth.
    $depth = 0
    $started = $false
    $blockMethods = @()
    foreach ($next in $lines) {
        if ($next -eq $line) { $started = $true }
        if (-not $started) { continue }
        foreach ($match in [regex]::Matches($next, '"(?<verb>GET|POST|PUT|DELETE|PATCH)"\.equals\(method\)')) {
            $blockMethods += $match.Groups['verb'].Value
        }
        foreach ($char in $next.ToCharArray()) {
            if ($char -eq '{') { $depth++ }
            if ($char -eq '}') { $depth-- }
        }
        if ($started -and $depth -le 0 -and $next -ne $line) { break }
    }
    foreach ($method in @($blockMethods | Sort-Object -Unique)) { $dispatch += ($method + ' ' + $prefix + '/*') }
}
$dispatch = @($dispatch | Sort-Object -Unique)
if ($dispatch.Count -eq 0) {
    $problems += 'no dispatch branch could be discovered (the discovery pattern may have broken)'
}

foreach ($entry in $dispatch) {
    if ($declared -notcontains $entry) {
        $problems += ('the server handles ' + $entry + ' but its allowed-method list does not declare it (the request would be rejected with 405)')
    }
}
foreach ($entry in $declared) {
    if ($dispatch -notcontains $entry) {
        $problems += ('the server allows ' + $entry + ' but no dispatch branch handles it (the request would fall through to 404)')
    }
}

Write-Host ('server dispatch check: ' + $declared.Count + ' declared method(s) compared with ' + $dispatch.Count + ' dispatch branch(es)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' dispatch/allowed-method difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: add the missing dispatch branch, or remove the method from the allowed list.'
    exit 1
}
Write-Host 'OK: the allowed methods and the dispatch branches agree'
exit 0
