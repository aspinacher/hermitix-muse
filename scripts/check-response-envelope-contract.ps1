param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-response-envelope-contract.ps1 - the response envelope in the contract must match the server (2026-12-11)
#
# Purpose: every JSON response of the service is wrapped in an envelope: code, message, an optional data
#   payload and a traceId (the same traceId also travels in the X-Trace-Id response header). The contract
#   describes that envelope as components/schemas/Envelope, but the field layer check (step 57) cannot cover
#   it: Envelope has no Java or Rust counterpart of the same name, because the server builds it as a plain
#   Map inside MuseHttpServer.envelope(...). A 2026-12-11 audit found the contract listed only
#   code / message / traceId while the implementation also writes a data key (omitted when the payload is
#   null, so failure responses carry no data). The contract was missing that field, which means a client
#   generated from the contract would not know about the payload at all.
#
#   This check compares the two sides directly:
#     (a) the contract envelope declares exactly code / message / data / traceId;
#     (b) the required list is exactly code / message / traceId -- data is optional, because the server omits
#         it when there is no payload;
#     (c) the keys the server actually puts into the envelope map are exactly the contract properties.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-response-envelope-contract.ps1
# Exit: 0 = the contract envelope and the server envelope agree; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Read-ContractEnvelope {
    $lines = [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))
    $properties = @()
    $required = @()
    $capturing = $false
    $inProperties = $false
    foreach ($line in $lines) {
        if ($line -match '^\s{4}Envelope:') { $capturing = $true; continue }
        if ($capturing -and $line -match '^\s{4}[A-Za-z0-9_]+:') { break }
        if (-not $capturing) { continue }
        if ($line -match '^\s{6}required:\s*\[(?<list>[^\]]*)\]') {
            $required = @($Matches['list'] -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
            continue
        }
        if ($line -match '^\s{6}properties:') { $inProperties = $true; continue }
        if ($inProperties -and $line -match '^\s{8}([a-zA-Z][a-zA-Z0-9_]*):') { $properties += $Matches[1] }
    }
    return @{ Properties = @($properties | Sort-Object -Unique); Required = @($required | Sort-Object -Unique) }
}

function Read-ServerEnvelopeKeys {
    $file = Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter 'MuseHttpServer.java' | Select-Object -First 1
    if ($null -eq $file) { return @() }
    $keys = @()
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    $capturing = $false
    foreach ($line in $lines) {
        if ($line -match 'private static Map<String, Object> envelope') { $capturing = $true; continue }
        if ($capturing -and $line -match '^\s{4}\}' ) { break }
        if ($capturing -and $line -match 'result\.put\("(?<key>[a-zA-Z0-9_]+)"') { $keys += $Matches['key'] }
    }
    return @($keys | Sort-Object -Unique)
}

$contract = Read-ContractEnvelope
$server = Read-ServerEnvelopeKeys

$expectedContract = @('code', 'data', 'message', 'traceId') | Sort-Object
$expectedRequired = @('code', 'message', 'traceId') | Sort-Object

if ($contract.Properties.Count -eq 0) {
    $problems += 'could not read the Envelope schema from the contract'
} else {
    $actual = @($contract.Properties | Sort-Object)
    $missing = @($expectedContract | Where-Object { $actual -notcontains $_ })
    $extra = @($actual | Where-Object { $expectedContract -notcontains $_ })
    foreach ($key in $missing) { $problems += ('the contract envelope is missing the property ' + $key) }
    foreach ($key in $extra) { $problems += ('the contract envelope declares an unknown property ' + $key) }

    $actualRequired = @($contract.Required | Sort-Object)
    $missingRequired = @($expectedRequired | Where-Object { $actualRequired -notcontains $_ })
    $extraRequired = @($actualRequired | Where-Object { $expectedRequired -notcontains $_ })
    foreach ($key in $missingRequired) { $problems += ('the contract envelope must require ' + $key) }
    foreach ($key in $extraRequired) { $problems += ('the contract envelope must NOT require ' + $key + ' (the server omits data when there is no payload)') }
}

if ($server.Count -eq 0) {
    $problems += 'could not read the server envelope implementation'
} else {
    $actualServer = @($server | Sort-Object)
    $contractKeys = @($contract.Properties | Sort-Object)
    foreach ($key in $actualServer) {
        if ($contractKeys -notcontains $key) { $problems += ('the server envelope writes ' + $key + ' but the contract does not declare it') }
    }
    foreach ($key in $contractKeys) {
        if ($actualServer -notcontains $key) { $problems += ('the contract declares ' + $key + ' but the server envelope never writes it') }
    }
}

Write-Host ('response envelope contract check: contract properties=[' + ($contract.Properties -join ',') + '] server keys=[' + ($server -join ',') + ']')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' envelope mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: align the contract Envelope schema with MuseHttpServer.envelope(...).'
    exit 1
}
Write-Host 'OK: the contract response envelope matches the server envelope (code / message / optional data / traceId)'
exit 0
