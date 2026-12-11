param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-openapi-methods-match-server-layered.ps1 - contract methods vs server methods, split by route level (2026-12-12)
#
# Purpose: step 95 compares the contract's methods with the server's allowed methods, but it normalises both sides to the
#   "resource" path, which merges two different route levels into one set:
#     * resource level: /api/muse/materials            -> GET, POST   (the collection)
#     * id level:      /api/muse/materials/{id}        -> PUT, DELETE, POST (one entry)
#   After the merge, dropping POST from the collection's allowed set could not be detected, because the id-level branch
#   still allows POST on the same resource. This check compares the two levels separately:
#     * the contract's "/api/muse/x"    is compared with the server's exact-path set (EXACT_API_METHODS);
#     * the contract's "/api/muse/x/{id}" is compared with the server's prefix-branch set;
#     * and the reverse direction as well, so an allowed method that the contract does not document is reported too.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-openapi-methods-match-server-layered.ps1
# Exit: 0 = the documented methods match the allowed methods at both levels; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
if (-not (Test-Path -LiteralPath $contractPath -PathType Leaf)) { Write-Host 'FAILED: contracts/muse-openapi.yaml is missing'; exit 1 }
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MuseHttpServer.java is missing'; exit 1 }

function Get-NormalisedPath {
    param([string]$Path)
    return ('/' + $Path.TrimStart('/')).TrimEnd('/')
}

# Contract side: keep the path item as written (with or without a {id} placeholder) and collect its methods.
$contractResource = @{}
$contractItem = @{}
$inPaths = $false
$current = $null
foreach ($line in [System.IO.File]::ReadAllLines($contractPath)) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if (-not $inPaths) { continue }
    if ($line -match '^\S') { break }
    if ($line -match '^  (?<path>/[^:]+):\s*$') {
        $current = Get-NormalisedPath $Matches['path']
        $isItem = $current -match '/\{[^}]+\}$'
        if (-not $contractResource.ContainsKey($current)) { $contractResource[$current] = @() }
        if (-not $contractItem.ContainsKey($current)) { $contractItem[$current] = $isItem }
        continue
    }
    if ($null -eq $current) { continue }
    if ($line -match '^    (?<method>get|post|put|delete|patch):\s*$') {
        $contractResource[$current] += $Matches['method'].ToUpperInvariant()
    }
}
foreach ($key in @($contractResource.Keys)) { $contractResource[$key] = @($contractResource[$key] | Sort-Object -Unique) }
if ($contractResource.Count -eq 0) {
    $problems += 'no contract operation could be discovered (the discovery pattern may have broken)'
}

# Server side: exact paths (resource level) and prefix branches (id level), kept apart.
$server = [System.IO.File]::ReadAllText($serverPath)
$serverExact = @{}
foreach ($match in [regex]::Matches($server, 'Map\.entry\("(?<path>[^"]*)",\s*Set\.of\((?<methods>[^)]*)\)')) {
    $path = Get-NormalisedPath $match.Groups['path'].Value
    if (-not $serverExact.ContainsKey($path)) { $serverExact[$path] = @() }
    foreach ($verb in [regex]::Matches($match.Groups['methods'].Value, '"(?<verb>[A-Z]+)"')) {
        $serverExact[$path] += $verb.Groups['verb'].Value
    }
}
$serverPrefix = @{}
# The id-level branches are one-liners: if (path.startsWith("/api/muse/x/")) return Set.of("PUT", "DELETE");
# They are read line by line (the exact parentheses around startsWith vary between call sites), which is more robust than
# matching the whole statement with one regular expression.
foreach ($line in [System.IO.File]::ReadAllLines($serverPath)) {
    # One match per line: a second -match would overwrite $Matches and lose the prefix capture group.
    $prefixMatch = [regex]::Match($line, 'path\.startsWith\("(?<prefix>/?api/muse/[^"]*)"\)')
    if (-not $prefixMatch.Success) { continue }
    if ($line -notmatch 'return\s+Set\.of\(') { continue }
    $prefix = Get-NormalisedPath $prefixMatch.Groups['prefix'].Value
    $verbs = @()
    foreach ($verb in [regex]::Matches($line, '"(?<verb>[A-Z]+)"')) { $verbs += $verb.Groups['verb'].Value }
    if ($verbs.Count -eq 0) { continue }
    if (-not $serverPrefix.ContainsKey($prefix)) { $serverPrefix[$prefix] = @() }
    $serverPrefix[$prefix] += $verbs
}
if ($server -match '"/health"\.equals\(path\)') {
    if (-not $serverExact.ContainsKey('/health')) { $serverExact['/health'] = @() }
    $serverExact['/health'] += 'GET'
}
foreach ($key in @($serverExact.Keys)) { $serverExact[$key] = @($serverExact[$key] | Sort-Object -Unique) }
foreach ($key in @($serverPrefix.Keys)) { $serverPrefix[$key] = @($serverPrefix[$key] | Sort-Object -Unique) }
if ($serverExact.Count -eq 0 -or $serverPrefix.Count -eq 0) {
    $problems += 'the server method sets could not be discovered (the discovery pattern may have broken)'
}

function Compare-Level {
    param([hashtable]$Contract, [hashtable]$Server, [bool]$IsItemLevel)
    foreach ($path in @($Contract.Keys | Sort-Object)) {
        $itemLevel = $ContractItem[$path]
        if ($itemLevel -ne $IsItemLevel) { continue }
        $documented = $Contract[$path]
        $allowed = $null
        if ($IsItemLevel) {
            $resource = Get-NormalisedPath ([regex]::Replace($path, '/\{[^}]+\}$', ''))
            if ($Server.ContainsKey($resource)) { $allowed = $Server[$resource] }
        } else {
            if ($Server.ContainsKey($path)) { $allowed = $Server[$path] }
        }
        if ($null -eq $allowed) { continue }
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
}

# The helper needs the item-level flag per contract path; expose it through a script-scoped variable.
$script:ContractItem = $contractItem
$script:Problems = $problems
$script:CompareLevel = {
    param([hashtable]$Contract, [hashtable]$Server, [bool]$IsItemLevel)
    foreach ($path in @($Contract.Keys | Sort-Object)) {
        if ($script:ContractItem[$path] -ne $IsItemLevel) { continue }
        $documented = $Contract[$path]
        $allowed = $null
        if ($IsItemLevel) {
            $resource = Get-NormalisedPath ([regex]::Replace($path, '/\{[^}]+\}$', ''))
            if ($Server.ContainsKey($resource)) { $allowed = $Server[$resource] }
        } else {
            if ($Server.ContainsKey($path)) { $allowed = $Server[$path] }
        }
        if ($null -eq $allowed) { continue }
        foreach ($method in $documented) {
            if ($allowed -notcontains $method) {
                $script:Problems += ('the contract documents ' + $method + ' ' + $path + ' but the server allows only ' + (($allowed | Sort-Object) -join '/'))
            }
        }
        foreach ($method in $allowed) {
            if ($documented -notcontains $method) {
                $script:Problems += ('the server allows ' + $method + ' ' + $path + ' but the contract does not document it')
            }
        }
    }
}

& $script:CompareLevel $contractResource $serverExact $false
& $script:CompareLevel $contractResource $serverPrefix $true
$problems = $script:Problems

Write-Host ('openapi layered method check: ' + $contractResource.Count + ' documented path item(s) compared against ' + $serverExact.Count + ' resource and ' + $serverPrefix.Count + ' id-level server route(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' layered method difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: allow the documented method on the server, or document (or remove) the undocumented one.'
    exit 1
}
Write-Host 'OK: the documented methods match the allowed methods at both the resource and the id level'
exit 0
