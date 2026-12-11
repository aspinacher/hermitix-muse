param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-server-limit-keys-client-consumed.ps1 - server-side limit keys must also be consumed by a client (2026-12-12)
#
# Purpose: the server keeps its business limits in muse_setting and rejects oversized input with a readable message.
#   A client that does not read the same key lets the user fill something the server will reject, so the user only
#   learns about the limit after submitting. Three audits (2026-12-12) found exactly this pattern:
#     * preference.selector.max.entries -- the client checked one of the two server checks;
#     * purpose.terms.max             -- the client did not read the key at all;
#     * material.tags.max.count       -- the client counted after the fact.
#
#   This check compares the setting keys that the server uses for a limit (read through setting(...)) with the keys the
#   clients read from the bootstrap settings. A key may legitimately be client-less when the client has no input for it
#   (for example online.query.max.length: the desktop client has no online search box); such keys are listed in
#   docs/方案文档/客户端限制缺口台账.md as 「客户端无此输入」 and must be listed there, otherwise this check reports them.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-server-limit-keys-client-consumed.ps1
# Exit: 0 = every server limit key is consumed by a client or explicitly listed as client-less; 1 = N keys listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$clientText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$cliText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter '*.rs')) {
    $cliText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$allClients = $clientText + $cliText

# The keys the server uses for a limit: a setting(...) read inside a class that also validates an upper bound.
$limitKeys = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, 'setting(?:Int)?\("(?<key>[a-z][a-z0-9_.]*(?:max|limit|count|batch)[a-z0-9_.]*)"\)')) {
        $limitKeys += $match.Groups['key'].Value
    }
}
$limitKeys = @($limitKeys | Sort-Object -Unique)
if ($limitKeys.Count -eq 0) {
    $problems += 'no server limit key could be discovered (the discovery pattern may have broken)'
}

$ledgerPath = Join-Path $root 'docs\方案文档\客户端限制缺口台账.md'
$ledger = if (Test-Path -LiteralPath $ledgerPath -PathType Leaf) { [System.IO.File]::ReadAllText($ledgerPath) } else { '' }

$missing = @()
foreach ($key in $limitKeys) {
    if ($allClients.Contains($key)) { continue }
    if ($ledger.Contains($key)) { continue }
    $missing += $key
}
foreach ($key in $missing) {
    $problems += ('the server enforces the limit ' + $key + ' but no client reads it and the client limits ledger does not list it either')
}

Write-Host ('server limit keys check: ' + $limitKeys.Count + ' key(s) compared with the clients and the ledger')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' limit key(s) without a client consumer')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: read the key in the client (and use it before submitting), or list it in the client limits ledger with the reason.'
    exit 1
}
Write-Host 'OK: every server limit key is read by a client or explicitly listed in the client limits ledger'
exit 0
