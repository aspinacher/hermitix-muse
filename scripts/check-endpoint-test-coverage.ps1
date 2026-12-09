param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-endpoint-test-coverage.ps1 - every OpenAPI endpoint must be touched by a server test (2026-12-10)
#
# Purpose: after the contract-to-server reconciliation (check-openapi-endpoint-coverage.ps1) proved
#   that all 31 endpoints are routed, the next question is whether any of them is exercised. Scanning
#   the server test sources showed two endpoints -- /api/muse/materials/import and
#   /api/muse/materials/export -- that no server test had ever touched: the feature was covered at
#   the service layer and in the e2e script, but the HTTP routing layer itself was untested. That is
#   exactly where the historical bug lived: POST /api/muse/materials/refresh was swallowed by the
#   /api/muse/materials/{id} prefix branch and only a smoke run caught it.
#
# This check requires every path declared in the contract to appear literally in the server test
# sources. It is deliberately one-directional (contract -> test): tests may legitimately exercise
# paths that the contract does not declare (internal endpoints), but a declared endpoint that no test
# touches is an endpoint whose behaviour can silently rot.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-endpoint-test-coverage.ps1
# Exit: 0 = every contract endpoint is touched by a server test; 1 = N endpoints listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
$testRoot = Join-Path $root 'server\src\test'
foreach ($required in @($contractPath, $testRoot)) {
    if (-not (Test-Path -LiteralPath $required)) { throw ('required path missing: ' + $required) }
}

$contractText = [System.IO.File]::ReadAllText($contractPath)
$paths = @()
$inPaths = $false
foreach ($line in ($contractText -split "`n")) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if ($inPaths -and $line -match '^\S') { break }
    if (-not $inPaths) { continue }
    if ($line -match '^  (/[^:]*):\s*$') { $paths += $Matches[1] }
}

$testText = ''
foreach ($file in (Get-ChildItem -LiteralPath $testRoot -Recurse -File -Filter '*.java')) {
    $testText += [System.IO.File]::ReadAllText($file.FullName)
}

$problems = @()
foreach ($path in $paths) {
    # Strip path parameters: /api/muse/draws/{id} is tested through /api/muse/draws/<some-id>.
    $probe = ($path -replace '\{[^}]+\}', '').TrimEnd('/')
    if ($probe.Length -eq 0) { continue }
    if (-not $testText.Contains($probe)) {
        $problems += ('contract endpoint is never touched by a server test: ' + $path)
    }
}

Write-Host ('endpoint test coverage check: ' + $paths.Count + ' contract path(s) scanned against the server test sources')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' contract endpoint(s) have no server test touching them')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: add a server test for the endpoint (HTTP layer when the routing itself is at risk), or remove the endpoint from the contract.'
    exit 1
}
Write-Host 'OK: every contract endpoint is touched by a server test'
exit 0
