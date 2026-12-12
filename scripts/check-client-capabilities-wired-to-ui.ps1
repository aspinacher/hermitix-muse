param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-capabilities-wired-to-ui.ps1 - a client capability nobody calls is a feature gap (2026-12-12)
#
# Purpose: the other checks ask "does the client call anything the server does not have?" (step 91). This one asks the
#   opposite: "does the server offer something no client surface ever calls?" The muse-client library exposes helpers for
#   every server operation, but a helper that neither the desktop app nor the CLI ever calls is a capability the user can
#   never reach -- a silent feature gap, invisible to every other check.
#
#   How it works:
#     * client capabilities: the endpoints built by the public methods of muse-client, identified by ENDPOINT rather than by
#       method name (refresh and refresh_with_trace are two wrappers around one endpoint, and an uncalled wrapper does not
#       make the endpoint unreachable when its sibling is called);
#     * callers: the desktop app and the CLI mentioning any of those method names outside the client library;
#     * an endpoint with no caller is reported unless it is registered in the client capability wiring ledger, which records
#       the known product-level debts so that the count of known gaps cannot grow silently.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-capabilities-wired-to-ui.ps1
# Exit: 0 = every client capability is called, or is registered as a known debt; 1 = N unregistered gaps listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$clientDir = Join-Path $root 'crates\muse-client\src'
if (-not (Test-Path -LiteralPath $clientDir -PathType Container)) { Write-Host 'FAILED: crates/muse-client/src is missing'; exit 1 }

# Client capabilities: the endpoints built by the public methods of muse-client.
$capabilityEndpoints = @{}
foreach ($file in (Get-ChildItem $clientDir -Recurse -File -Filter '*.rs')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    $current = $null
    $endpoints = @()
    foreach ($line in $lines) {
        if ($line -match 'pub\s+fn\s+(?<name>[a-z_][a-z0-9_]*)\s*\(') {
            if ($null -ne $current -and $endpoints.Count -gt 0) {
                foreach ($endpoint in $endpoints) {
                    if (-not $capabilityEndpoints.ContainsKey($endpoint)) { $capabilityEndpoints[$endpoint] = @() }
                    $capabilityEndpoints[$endpoint] += $current
                }
            }
            $current = $Matches['name']
            $endpoints = @()
            continue
        }
        if ($null -eq $current) { continue }
        foreach ($match in [regex]::Matches($line, '/api/muse/[^"\s]*')) {
            $path = [regex]::Replace($match.Value, '\{[a-zA-Z_][a-zA-Z0-9_]*\}', '{}')
            $path = $path.TrimEnd('?')
            $endpoints += $path
        }
    }
    if ($null -ne $current -and $endpoints.Count -gt 0) {
        foreach ($endpoint in $endpoints) {
            if (-not $capabilityEndpoints.ContainsKey($endpoint)) { $capabilityEndpoints[$endpoint] = @() }
            $capabilityEndpoints[$endpoint] += $current
        }
    }
}
$capabilities = @($capabilityEndpoints.Keys | Sort-Object -Unique)
if ($capabilities.Count -eq 0) {
    $problems += 'no client capability could be discovered (the discovery pattern may have broken)'
}

# Callers: the desktop app and the CLI, excluding the client library itself.
$callerText = ''
foreach ($dir in @((Join-Path $root 'apps\desktop\src'), (Join-Path $root 'crates\muse-cli\src'))) {
    if (-not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
    foreach ($file in (Get-ChildItem $dir -Recurse -File -Filter '*.rs')) {
        $callerText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
    }
}
if ($callerText.Length -eq 0) { $problems += 'no caller source could be read' }

# Known debts: the wiring ledger records the capabilities that are implemented but not reachable yet.
$ledgerPath = Join-Path $root 'docs\方案文档\客户端能力接线台账.md'
$ledger = if (Test-Path -LiteralPath $ledgerPath -PathType Leaf) { [System.IO.File]::ReadAllText($ledgerPath) } else { '' }

$unwired = @()
foreach ($endpoint in $capabilities) {
    $called = $false
    foreach ($method in $capabilityEndpoints[$endpoint]) {
        if ($callerText -match ('\b' + [regex]::Escape($method) + '\b')) { $called = $true; break }
    }
    if (-not $called) { $unwired += $endpoint }
}
foreach ($endpoint in $unwired) {
    $methods = ($capabilityEndpoints[$endpoint] | Sort-Object -Unique) -join '/'
    if ($ledger.Contains($endpoint)) { continue }
    $problems += ('the client offers ' + $endpoint + ' (' + $methods + ') but neither the desktop app nor the CLI calls it, and it is not registered in the client capability wiring ledger')
}

Write-Host ('client capability wiring check: ' + $capabilities.Count + ' capability endpoint(s) checked; ' + $unwired.Count + ' unwired, registered in the ledger: ' + (@($unwired | Where-Object { $ledger.Contains($_) }).Count) + ' (debt or user ruling)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' unregistered capability wiring gap(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: call the capability from the desktop app or the CLI, or register it in docs/方案文档/客户端能力接线台账.md.'
    exit 1
}
Write-Host 'OK: every client capability is called, or is registered in the wiring ledger (debt or user ruling)'
exit 0
