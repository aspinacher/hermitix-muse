param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-limits-ledger-honest.ps1 - the client limits ledger must not claim more than the code does (2026-12-12)
#
# Purpose: docs/方案文档/客户端限制缺口台账.md lists the server-side length and count limits and states, for each one,
#   whether the desktop client already consumes it. A ledger like that can rot: if a key is listed as "fixed" but the
#   client only mentions the key name in a comment (or stopped reading it), the table keeps claiming a guarantee the
#   code no longer provides. The 2026-12-12 audit confirmed the nine listed keys are all present in the desktop
#   sources, but a bare key-name match is weak evidence: it does not prove the value is actually read.
#
#   This check therefore requires, for every key the ledger marks as consumed, that the desktop client READS that key
#   from the bootstrap settings (settings.get("the.key")), and that no hard-coded literal is used instead. Keys the
#   ledger still lists as gaps are reported as gaps (their absence from the client is expected).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-limits-ledger-honest.ps1
# Exit: 0 = the ledger agrees with the code; 1 = N disagreements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$ledgerPath = Join-Path $root 'docs\方案文档\客户端限制缺口台账.md'
if (-not (Test-Path -LiteralPath $ledgerPath -PathType Leaf)) {
    Write-Host 'FAILED: the client limits ledger is missing'
    exit 1
}
$ledger = [System.IO.File]::ReadAllText($ledgerPath)

$desktopText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $desktopText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}

# Keys the ledger presents as consumed (the "已修" section) must be read from the bootstrap settings.
$claimed = @()
if ($ledger -match '(?s)## 已修(.*?)(?=\n## )') {
    $section = $Matches[1]
    $claimed = @([regex]::Matches($section, '`(material\.[a-z0-9_.]+|preference\.[a-z0-9_.]+|project\.[a-z0-9_.]+|purpose\.[a-z0-9_.]+)`') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
}
if ($claimed.Count -eq 0) {
    $problems += 'the ledger lists no consumed key (the 已修 section is missing or empty)'
}
foreach ($key in $claimed) {
    if ($desktopText -notmatch ('settings\.get\("' + [regex]::Escape($key) + '"\)')) {
        $problems += ('the ledger marks ' + $key + ' as consumed, but the desktop client never reads it from the bootstrap settings')
    }
}

# The client must not carry a hard-coded length limit: every set_max_length call must use a variable.
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -match 'set_max_length\(\s*[0-9]+\s*\)') {
            $problems += ($file.Name + ':' + ($i + 1) + ' hard-codes an input length limit')
        }
    }
}

Write-Host ('client limits ledger check: ' + $claimed.Count + ' key(s) claimed as consumed verified against the desktop sources')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' ledger/code disagreement(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: read the limit from the bootstrap settings, or move the key back to the gap table.'
    exit 1
}
Write-Host 'OK: every key the ledger claims as consumed is really read from the bootstrap settings'
exit 0
