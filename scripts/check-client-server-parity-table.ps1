param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-server-parity-table.ps1 - the parity table must match the code on both ends (2026-12-12)
#
# Purpose: docs/方案文档/两端口径对照表.md records, for every setting key, which side consumes it and whether the two
#   ends agree. A table like that can rot: if a key is removed from the server or the client, the table would still claim
#   the two ends agree, and the next reader would trust it.
#
#   This check verifies that every key listed in the table is really present in BOTH the server sources and the client
#   sources, and that the table itself is not empty. Keys the table explicitly marks as client-not-consumed are still
#   required to exist on the server (that is where they are enforced); their client side may be absent, but the table must
#   say so in the same row.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-server-parity-table.ps1
# Exit: 0 = the table agrees with the sources; 1 = N disagreements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$tablePath = Join-Path $root 'docs\方案文档\两端口径对照表.md'
if (-not (Test-Path -LiteralPath $tablePath -PathType Leaf)) {
    Write-Host 'FAILED: the client/server parity table is missing'
    exit 1
}

$serverText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $serverText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
$clientText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter '*.rs')) {
    $clientText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}

$table = [System.IO.File]::ReadAllText($tablePath)
$keys = @()
# Only setting keys count: they contain a dot and never end in a source-file suffix (ui_shell.rs is a file, not a key).
foreach ($match in [regex]::Matches($table, '(?m)^\|[^\r\n]*?`(?<key>[a-z][a-z0-9_]*(?:\.[a-z0-9_]+)+)`')) {
    $candidate = $match.Groups['key'].Value
    if ($candidate -match '\.(rs|java|xml|md|json|ps1|py|sh|log|toml|yaml|yml)$') { continue }
    $keys += $candidate
}
$keys = @($keys | Sort-Object -Unique)
if ($keys.Count -eq 0) {
    $problems += 'the parity table lists no setting key'
}

$checked = 0
foreach ($key in $keys) {
    $checked++
    if ($serverText -notmatch [regex]::Escape($key)) {
        $problems += ('the parity table lists ' + $key + ' but the server sources no longer mention it')
    }
    if ($clientText -notmatch [regex]::Escape($key)) {
        # A key the client does not consume must be marked as such in the same table (the row says 客户端不消费).
        $row = @($table -split "`n" | Where-Object { $_.Contains('`' + $key + '`') })
        $marked = @($row | Where-Object { $_ -match '客户端未消费|不消费' })
        if ($marked.Count -eq 0) {
            $problems += ('the parity table lists ' + $key + ' but neither the desktop nor the CLI client mentions it, and the row does not say 客户端未消费')
        }
    }
}

Write-Host ('client/server parity table check: ' + $checked + ' key(s) verified against both sides')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' parity table disagreement(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update the table and the code together; the table may not claim a key the code dropped.'
    exit 1
}
Write-Host 'OK: every key in the parity table exists on the server, and on the client or is marked client-not-consumed'
exit 0
