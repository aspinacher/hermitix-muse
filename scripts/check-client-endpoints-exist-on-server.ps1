param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-endpoints-exist-on-server.ps1 - every endpoint the client calls must exist on the server (2026-12-12)
#
# Purpose: the client (crates/muse-client) builds URLs like "/api/muse/materials/{id}?action={action}" and the server
#   (MuseHttpServer) dispatches them with a mix of exact comparisons and prefix branches. Nothing compared the two lists:
#   the contract checks cover the OpenAPI document and the field layer, and the auth check covers the exempt-endpoint set,
#   but a client call for a path the server does not route would only fail at runtime with a 404.
#
#   This check normalises both sides and compares them:
#     * client side: every "/api/muse/..." literal in crates/muse-client, with the query string removed and the path
#       parameter placeholders collapsed ("{id}" and "{action}" become "{}"), so one path shape is one entry;
#     * server side: the exact paths compared in MuseHttpServer plus the prefix branches ("/api/muse/materials/" etc.),
#       which cover the per-id routes.
#   A client endpoint is covered when the server has the same exact path or a prefix branch that matches it.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-endpoints-exist-on-server.ps1
# Exit: 0 = every client endpoint is routed by the server; 1 = N endpoints listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$clientText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-client\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MuseHttpServer.java is missing'; exit 1 }
$serverText = [System.IO.File]::ReadAllText($serverPath)

# Client endpoints: strip the query string and collapse path placeholders.
$clientPaths = @()
foreach ($match in [regex]::Matches($clientText, '"/(?<path>api/muse/[^"?]*)\??[^"]*"')) {
    $path = $match.Groups['path'].Value
    $path = [regex]::Replace($path, '\{[a-zA-Z_][a-zA-Z0-9_]*\}', '{}')
    $clientPaths += $path
}
$clientPaths = @($clientPaths | Sort-Object -Unique)
if ($clientPaths.Count -eq 0) {
    $problems += 'no client endpoint could be discovered (the discovery pattern may have broken)'
}

# Method layer: every self.get/post/put/delete/patch call pairs a method with a path, and the server must allow that
# method for that path (a path that exists but rejects the method would fail at runtime with 405).
$clientMethodCalls = @()
$callPattern = 'self\.(?<method>get|post|put|delete|patch)\((?:&)?(?:format!\()?"(?<path>/api/muse/[^"]*)\??[^"]*"'
foreach ($match in [regex]::Matches($clientText, $callPattern)) {
    $method = $match.Groups['method'].Value.ToUpperInvariant()
    $path = [regex]::Replace($match.Groups['path'].Value, '\{[a-zA-Z_][a-zA-Z0-9_]*\}', '{}')
    $clientMethodCalls += [pscustomobject]@{ method = $method; path = $path }
}
# A few calls build the URL through a helper (materials_query, history_query); those helpers carry an api/muse path
# literal, which the path layer above already covers. The method is still recorded so the method layer can check it.
foreach ($match in [regex]::Matches($clientText, 'self\.(?<method>get|post|put|delete|patch)\(&(?<fn>[a-z_][a-z0-9_]*)\(')) {
    $helper = $match.Groups['fn'].Value
    $helperBody = [regex]::Match($clientText, 'fn ' + [regex]::Escape($helper) + '\([^)]*\)[^{]*\{[^}]*?"(?<path>/api/muse/[^"]*)\??[^"]*"', 'Singleline')
    if ($helperBody.Success) {
        $method = $match.Groups['method'].Value.ToUpperInvariant()
        $path = [regex]::Replace($helperBody.Groups['path'].Value, '\{[a-zA-Z_][a-zA-Z0-9_]*\}', '{}')
        $clientMethodCalls += [pscustomobject]@{ method = $method; path = $path }
    }
}

# Server side: exact paths compared with equals(...) and prefix branches used with startsWith(...).
$serverExact = @()
foreach ($match in [regex]::Matches($serverText, '"/(?<path>api/muse/[^"]*)"\.equals\(path\)')) {
    $serverExact += $match.Groups['path'].Value
}
$serverPrefix = @()
foreach ($match in [regex]::Matches($serverText, 'path\.startsWith\("/(?<path>api/muse/[^"]*)"\)')) {
    $serverPrefix += $match.Groups['path'].Value
}
$serverExact = @($serverExact | Sort-Object -Unique)
# Server allowed methods: the exact map (EXACT_API_METHODS) and the prefix branches in allowedMethods(...).
$serverMethodByPath = @{}
foreach ($match in [regex]::Matches($serverText, 'Map\.entry\("(?<path>/api/muse/[^"]*)",\s*Set\.of\((?<methods>[^)]*)\)')) {
    $methods = @()
    foreach ($m in [regex]::Matches($match.Groups['methods'].Value, '"(?<verb>[A-Z]+)"')) { $methods += $m.Groups['verb'].Value }
    $serverMethodByPath[$match.Groups['path'].Value] = $methods
}
$serverMethodByPrefix = @{}
foreach ($match in [regex]::Matches($serverText, 'path\.startsWith\("(?<prefix>/api/muse/[^"]*)"\)\)\s*return\s*Set\.of\((?<methods>[^)]*)\)')) {
    $methods = @()
    foreach ($m in [regex]::Matches($match.Groups['methods'].Value, '"(?<verb>[A-Z]+)"')) { $methods += $m.Groups['verb'].Value }
    $serverMethodByPrefix[$match.Groups['prefix'].Value] = $methods
}
# The generic guard path.startsWith("/api/muse/") only says "under /api/muse/"; it routes nothing by itself, so it must
# not count as coverage (otherwise any made-up child path would look routed). A real prefix branch names a resource:
# /api/muse/materials/, /api/muse/draws/, /api/muse/purposes/, /api/muse/preferences/, /api/muse/tags/, /api/muse/projects/.
$serverPrefix = @($serverPrefix | Where-Object { $_ -ne 'api/muse/' } | Sort-Object -Unique)
if ($serverExact.Count -eq 0) {
    $problems += 'no server route could be discovered (the discovery pattern may have broken)'
}

foreach ($path in $clientPaths) {
    $covered = $false
    if ($serverExact -contains $path) { $covered = $true }
    if (-not $covered) {
        foreach ($prefix in $serverPrefix) {
            if ($path.StartsWith($prefix)) { $covered = $true; break }
        }
    }
    if (-not $covered) {
        $problems += ('the client calls ' + $path + ' but the server routes no matching path or prefix branch')
    }
}

# Method layer comparison: the server's allowedMethods(path) set must contain the verb the client uses.
$methodChecked = 0
foreach ($call in $clientMethodCalls) {
    $methodChecked++
    $allowed = $null
    $key = $call.path
    if ($serverMethodByPath.ContainsKey($key)) { $allowed = $serverMethodByPath[$key] }
    if ($null -eq $allowed) {
        foreach ($prefix in ($serverMethodByPrefix.Keys | Sort-Object)) {
            if ($key.StartsWith($prefix)) { $allowed = $serverMethodByPrefix[$prefix]; break }
        }
    }
    if ($null -eq $allowed) { continue }
    if ($allowed -notcontains $call.method) {
        $problems += ('the client calls ' + $call.method + ' ' + $call.path + ' but the server allows only ' + (($allowed | Sort-Object) -join '/') + ' for that path')
    }
}

Write-Host ('client endpoint check: ' + $clientPaths.Count + ' client endpoint shape(s) and ' + $methodChecked + ' method call(s) compared with ' + $serverExact.Count + ' exact and ' + $serverPrefix.Count + ' prefix server route(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' client endpoint problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: route the endpoint on the server, or stop calling it from the client.'
    exit 1
}
Write-Host 'OK: every endpoint and method the client calls is allowed by the server'
exit 0
