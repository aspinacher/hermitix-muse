param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-requirement-implementation-anchors.ps1 - every functional requirement must point at real code (2026-12-11)
#
# Purpose: the traceability matrix proves that the requirement document mentions every FUNC, and the
#   requirement detail tables carry the acceptance criteria -- but until 2026-12-11 neither carried an
#   IMPLEMENTATION ANCHOR. So the chain "requirement -> implementation" was only checked between
#   documents: a FUNC could have no implementation at all and every gate would still pass. A 2026-12-11
#   audit added an anchor column to the FUNC table (server symbol + contract path, or the desktop file for
#   local preferences) and this check keeps every anchor honest:
#     * every FUNC row must have a non-empty anchor cell;
#     * every file path an anchor mentions must exist in the repository;
#     * every contract path an anchor mentions must exist in contracts/muse-openapi.yaml.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-requirement-implementation-anchors.ps1
# Exit: 0 = every FUNC points at existing code and contract paths; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$detailPath = Join-Path $root 'docs\需求文档\需求描述明细-2026-12-07.md'
$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
if (-not (Test-Path -LiteralPath $detailPath -PathType Leaf)) { throw 'requirement detail document missing' }
$detail = [System.IO.File]::ReadAllText($detailPath)
$contract = [System.IO.File]::ReadAllText($contractPath)

$problems = @()
$checked = 0
foreach ($line in ($detail -split "`r?`n")) {
    if ($line -notmatch '^\|\s*(FUNC-\d+)\s*\|') { continue }
    $id = $Matches[1]
    $cells = $line.Split('|')
    # The anchor cell is the one before the acceptance-criteria cell (last cell): header order is
    # 标识 | 需求 | 目的 | 优先级 | 状态 | 来源 | 实现锚点 | 验收标准.
    if ($cells.Count -lt 9) {
        $problems += ($id + ' has no implementation-anchor column (the table must gain the anchor column)')
        continue
    }
    $anchor = $cells[7].Trim()
    if (-not $anchor) {
        $problems += ($id + ' has an empty implementation anchor')
        continue
    }
    $checked++

    # File paths mentioned in the anchor must exist.
    foreach ($match in [regex]::Matches($anchor, '([A-Za-z0-9_./\\-]+\.(?:java|rs|kt|ts|sql|yaml|yml|json|ps1|py))')) {
        $relative = $match.Groups[1].Value -replace '\\', '/'
        # Only repository paths are checked: a bare file name such as ui-prefs.json is a RUNTIME file
        # (written to the user's profile directory), not a tracked source file.
        if ($relative -notmatch '/') { continue }
        if (-not (Test-Path -LiteralPath (Join-Path $root $relative) -PathType Leaf)) {
            $problems += ($id + ' anchor points at a file that does not exist: ' + $relative)
        }
    }
    # Contract paths mentioned in the anchor must exist in the OpenAPI contract.
    foreach ($match in [regex]::Matches($anchor, '(/api/[A-Za-z0-9_/{}/-]+|/health)')) {
        $route = $match.Groups[1].Value
        if (-not $contract.Contains($route + ':')) {
            $problems += ($id + ' anchor points at a contract path that the OpenAPI file does not declare: ' + $route)
        }
    }
}

Write-Host ('requirement implementation anchors check: ' + $checked + ' FUNC row(s) with anchors verified')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' requirement anchor problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: point the requirement at code that really exists, or implement the requirement.'
    exit 1
}
Write-Host 'OK: every functional requirement points at existing code and contract paths'
exit 0
