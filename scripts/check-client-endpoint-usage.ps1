param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-endpoint-usage.ps1 - client API paths must be declared in the OpenAPI contract (2026-12-10)
#
# Purpose: the contract is the only thing a third-party consumer has. Two dimensions were already
#   reconciled (contract <-> server routes, contract -> server tests); this check covers the third:
#   the paths the CLIENTS actually call. The CLI and the desktop client hard-code /api/muse/... URLs
#   in their sources, so a capability can be implemented and used by our own clients while being
#   absent from the contract -- consumers would then have no way to discover or call it.
#
# Matching rule: a client path is covered when it equals a contract path, or when it equals a contract
#   path plus one literal id segment (clients write concrete ids such as /api/muse/draws/d1, while the
#   contract declares /api/muse/draws/{id}). Stripping the last segment one at a time avoids the false
#   positives that a literal-only comparison produces.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-endpoint-usage.ps1
# Exit: 0 = every client path is declared in the contract; 1 = N undeclared paths listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
$clientRoots = @('crates\muse-client\src', 'crates\muse-cli\src', 'apps\desktop\src')
if (-not (Test-Path -LiteralPath $contractPath -PathType Leaf)) { throw 'contract missing' }

$contractText = [System.IO.File]::ReadAllText($contractPath)
$contractPaths = @()
$inPaths = $false
foreach ($line in ($contractText -split "`n")) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if ($inPaths -and $line -match '^\S') { break }
    if (-not $inPaths) { continue }
    if ($line -match '^  (/[^:]*):\s*$') { $contractPaths += ($Matches[1] -replace '\{[^}]+\}', '{param}') }
}

$clientText = ''
foreach ($clientRoot in $clientRoots) {
    $absolute = Join-Path $root $clientRoot
    if (-not (Test-Path -LiteralPath $absolute)) { continue }
    foreach ($file in (Get-ChildItem -LiteralPath $absolute -Recurse -File -Include '*.rs')) {
        $clientText += [System.IO.File]::ReadAllText($file.FullName)
    }
}

$used = New-Object System.Collections.Generic.HashSet[string]
foreach ($match in [regex]::Matches($clientText, '/api/muse/[A-Za-z0-9{}/._-]*')) {
    $path = $match.Value.TrimEnd('/')
    if ($path.Length -gt '/api/muse'.Length) { $used.Add($path) | Out-Null }
}

$problems = @()
foreach ($path in ($used | Sort-Object)) {
    $probe = ($path -replace '\{[^}]+\}', '{param}')
    $covered = $false
    $candidate = $probe
    # Try the path itself, then progressively drop trailing segments (literal ids in client code).
    for ($depth = 0; $depth -lt 3 -and $candidate; $depth++) {
        if ($contractPaths -contains $candidate) { $covered = $true; break }
        $candidate = $candidate.Substring(0, $candidate.LastIndexOf('/'))
    }
    if (-not $covered) { $problems += ('client calls an endpoint the contract does not declare: ' + $path) }
}

Write-Host ('client endpoint usage check: ' + $used.Count + ' client API path(s) checked against ' + $contractPaths.Count + ' contract path(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' client endpoint(s) are missing from the contract')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: declare the endpoint in contracts/muse-openapi.yaml (or stop calling it from the client).'
    exit 1
}
Write-Host 'OK: every API path the clients call is declared in the contract'
exit 0
