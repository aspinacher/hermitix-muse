param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-auth-contract-consistency.ps1 - the contract and the server must agree on authentication (2026-12-11)
#
# Purpose: the contract declares bearer authentication globally (security: [bearerAuth: []]) and exempts
#   GET /health with security: []. The server must agree on three points:
#     * the scheme is the same Bearer token check (the contract says type: http, scheme: bearer, and the
#       server compares the Authorization header against "Bearer " + MUSE_API_TOKEN);
#     * the set of endpoints that skip authentication is the same on both sides. On the server the health
#       endpoint answers BEFORE authenticate(request) is called (MuseHttpServer.route), and every path that
#       is not under /api/muse/ is rejected with 404 before authentication as well, so the exempt list is
#       exactly { GET /health };
#     * the comparison is constant time (MessageDigest.isEqual), so the token check cannot be timed. A plain
#       String.equals would leak the token byte by byte.
#   A 2026-12-11 audit found all three already correct; this check keeps them that way.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-auth-contract-consistency.ps1
# Exit: 0 = the contract and the server agree on authentication; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$contractLines = [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))
$contractText = ($contractLines -join "`n")

# (a) the scheme itself must be declared the same way.
if ($contractText -notmatch 'bearerAuth:\s*\{\s*type:\s*http,\s*scheme:\s*bearer') {
    $problems += 'the contract does not declare bearerAuth as { type: http, scheme: bearer }'
}
if ($contractText -notmatch '(?m)^security:\s*$' -and $contractText -notmatch '(?m)^security:\s*\[bearerAuth') {
    $problems += 'the contract does not declare a global security requirement'
}

# (b) the exempt endpoint list must match on both sides.
$contractExempt = @()
for ($i = 0; $i -lt $contractLines.Length; $i++) {
    if ($contractLines[$i] -notmatch '^\s+security:\s*\[\]') { continue }
    $path = ''
    $method = ''
    for ($k = $i; $k -ge 0; $k--) {
        if ($method -eq '' -and $contractLines[$k] -match '^    (get|post|put|delete|patch):') { $method = $Matches[1].ToUpperInvariant() }
        if ($contractLines[$k] -match '^  (/\S+):') { $path = $Matches[1]; break }
    }
    if ($path -ne '') { $contractExempt += ($method + ' ' + $path) }
}

$httpFile = Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter 'MuseHttpServer.java' | Select-Object -First 1
if ($null -eq $httpFile) {
    $problems += 'MuseHttpServer.java was not found'
} else {
    $httpLines = [System.IO.File]::ReadAllLines($httpFile.FullName)
    $serverExempt = @()
    $authLine = -1
    for ($i = 0; $i -lt $httpLines.Length; $i++) {
        if ($httpLines[$i] -match 'authenticate\(request\)') { $authLine = $i; break }
    }
    if ($authLine -lt 0) {
        $problems += 'the server never calls authenticate(request), so the token check cannot be verified'
    } else {
        for ($i = 0; $i -lt $authLine; $i++) {
            # Any verb branch placed before authenticate() is an intentional exemption (GET /health,
            # POST /api/web/login ...); the contract must declare security: [] for exactly the same set.
            if ($httpLines[$i] -match '"(?<m>GET|POST|PUT|DELETE|PATCH)"\.equals\(method\)\s*&&\s*"(?<p>[^"]+)"\.equals\(path\)') {
                $serverExempt += ($Matches['m'] + ' ' + $Matches['p'])
            }
        }
    }
    $httpText = ($httpLines -join "`n")
    if ($httpText -notmatch 'MessageDigest\.isEqual') {
        $problems += 'the server compares the token without MessageDigest.isEqual, so the check is not constant time'
    }
    if ($httpText -notmatch '"Bearer "\s*\+\s*apiToken') {
        $problems += 'the server does not compare the Authorization header against "Bearer " + apiToken'
    }
    foreach ($entry in $serverExempt) {
        if ($contractExempt -notcontains $entry) { $problems += ('the server exempts ' + $entry + ' from authentication but the contract does not declare security: [] for it') }
    }
    foreach ($entry in $contractExempt) {
        if ($serverExempt -notcontains $entry) { $problems += ('the contract exempts ' + $entry + ' from authentication but the server requires the token for it') }
    }
}

Write-Host ('auth contract consistency check: contract exempt=[' + ($contractExempt -join ',') + ']')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' authentication mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: align the security scheme, the exempt endpoint list, and keep the token comparison constant time.'
    exit 1
}
Write-Host 'OK: the contract and the server agree on bearer authentication (scheme, exempt list, constant-time compare)'
exit 0
