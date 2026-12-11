param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-uses-server-limits.ps1 - the desktop client must not hard-code input length limits (2026-12-11)
#
# Purpose: muse_setting is the single source of truth for length limits (the V16 migration says so explicitly:
#   "服务端读库校验，bootstrap 全量下发设置键，客户端（桌面端词条表单）按同键设置输入框上限 ⇒ 改库即时生效、
#   三端口径一致"). A 2026-12-11 audit found the desktop form hard-coded 120 for the material name while the
#   server read material.name.max.length (default 120, allowed 1..255). Change that setting in the database and
#   the client would still refuse names the server would accept -- two ports disagreeing about one limit.
#
#   This check has two parts:
#     * A rule (enforced here): the client may NEVER write a length limit as a literal number. set_max_length must
#       always use a value that came from the Limits struct, which is filled from the bootstrap settings.
#     * A ledger (docs/方案文档/客户端限制缺口台账.md): the length limits the client does not yet consume are
#       listed explicitly with the reason (some widgets have no max-length capability at all -- a GTK TextView has
#       none -- so they need a different mechanism such as a counter or a submit-time check). The ledger keeps
#       those gaps visible instead of letting them disappear into the source.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-uses-server-limits.ps1
# Exit: 0 = the desktop client hard-codes no input length limit and the ledger lists every unconsumed key; 1 = N problems.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$inventory = Join-Path $root 'docs\方案文档\设置键总表.md'
$lengthKeys = @()
if (Test-Path -LiteralPath $inventory -PathType Leaf) {
    $text = [System.IO.File]::ReadAllText($inventory)
    foreach ($match in [regex]::Matches($text, '(?m)^\|\s*`(?<k>[a-z][a-z0-9_.]*max\.length)`')) {
        $lengthKeys += $match.Groups['k'].Value
    }
} else {
    $problems += 'docs\方案文档\设置键总表.md is missing (run scripts/generate-settings-key-inventory.ps1)'
}

$desktopText = ''
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $desktopText += [System.IO.File]::ReadAllText($file.FullName) + "`n"
}

# Rule A: no hard-coded input length anywhere in the desktop client.
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -match 'set_max_length\(\s*[0-9]+\s*\)') {
            $problems += ($file.Name + ':' + ($i + 1) + ' hard-codes an input length limit; it must come from the server setting')
        }
    }
}

# The ledger must list every length limit key the client does not consume, so no gap stays invisible.
$ledgerPath = Join-Path $root 'docs\方案文档\客户端限制缺口台账.md'
if (-not (Test-Path -LiteralPath $ledgerPath -PathType Leaf)) {
    $problems += 'docs\方案文档\客户端限制缺口台账.md is missing (it lists the limits the client does not consume yet)'
} else {
    $ledger = [System.IO.File]::ReadAllText($ledgerPath)
    foreach ($key in $lengthKeys) {
        if ($desktopText.Contains($key)) { continue }
        if (-not $ledger.Contains($key)) {
            $problems += ('the desktop client does not consume ' + $key + ' and the ledger does not list it either')
        }
    }
}

Write-Host ('client server-limits check: ' + $lengthKeys.Count + ' length limit key(s); hard-coded limits forbidden; unconsumed keys must be listed')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' client limit problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: read the limit from the bootstrap settings, or list the gap in docs\方案文档\客户端限制缺口台账.md.'
    exit 1
}
Write-Host 'OK: the desktop client hard-codes no input length limit and every unconsumed key is on the ledger'
exit 0
