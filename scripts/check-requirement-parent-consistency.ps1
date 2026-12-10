param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-requirement-parent-consistency.ps1 - the SRS parent must cover the detailed requirement table (2026-12-11)
#
# Purpose: docs/需求文档/需求文档-2026-12-05.md is the SRS a reader opens first; the per-requirement detail
#   lives in docs/需求文档/需求描述明细-2026-12-07.md. On 2026-12-11 an audit found FUNC-11 (the explicit
#   negative-feedback feature, implemented and verified across all three ends) was MISSING from the parent:
#   not in the priority summary, not in the backward-traceability table, not in the forward-traceability table.
#   A reader of the parent would therefore believe there were only ten functional requirements. Nothing
#   caught it: the traceability check only compares the detail table with the matrix, never the two
#   requirement documents against each other.
#
# This check compares the two requirement documents: every FUNC in the detail table must also appear in the
#   parent (the parent may aggregate identifiers, for example "FUNC-06/08/09/11", so the parent side is
#   expanded before comparing), and the priority each FUNC gets in the detail table must match the
#   priority bucket the parent assigns it to.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-requirement-parent-consistency.ps1
# Exit: 0 = the parent and the detail table agree on every functional requirement; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$parentPath = Join-Path $root 'docs\需求文档\需求文档-2026-12-05.md'
$detailPath = Join-Path $root 'docs\需求文档\需求描述明细-2026-12-07.md'
if (-not (Test-Path -LiteralPath $parentPath -PathType Leaf)) { throw 'SRS parent document missing' }
if (-not (Test-Path -LiteralPath $detailPath -PathType Leaf)) { throw 'requirement detail document missing' }
$parent = [System.IO.File]::ReadAllText($parentPath)
$detail = [System.IO.File]::ReadAllText($detailPath)

$problems = @()

# --- detail side: FUNC -> priority -------------------------------------------------------
$detailPriorities = @{}
foreach ($line in ($detail -split "`r?`n")) {
    if ($line -notmatch '^\|\s*(FUNC-\d+)\s*\|') { continue }
    $cells = $line.Split('|')
    if ($cells.Count -lt 6) { continue }
    $id = $cells[1].Trim()
    $priority = $cells[4].Trim()
    $detailPriorities[$id] = $priority
}
if ($detailPriorities.Count -eq 0) { $problems += 'could not read any FUNC row from the detail table' }

# --- parent side: priority bucket -> FUNC set ---------------------------------------------
$parentFuncs = @{}
foreach ($line in ($parent -split "`r?`n")) {
    if ($line -notmatch '^\|\s*(Must|Should|Could)\s*\|') { continue }
    $cells = $line.Split('|')
    if ($cells.Count -lt 3) { continue }
    $bucket = $cells[1].Trim()
    $list = $cells[2].Trim()
    # Expand aggregate forms: "FUNC-01~05" covers FUNC-01..05, "FUNC-06/08/09/11" lists members explicitly.
    foreach ($match in [regex]::Matches($list, 'FUNC-(\d+)(?:~(\d+))?((?:/\d+)*)')) {
        $first = [int]$match.Groups[1].Value
        $last = if ($match.Groups[2].Success) { [int]$match.Groups[2].Value } else { $first }
        for ($n = $first; $n -le $last; $n++) { $parentFuncs['FUNC-' + $n.ToString('00')] = $bucket }
        foreach ($extra in [regex]::Matches($match.Groups[3].Value, '/(\d+)')) {
            $parentFuncs['FUNC-' + ([int]$extra.Groups[1].Value).ToString('00')] = $bucket
        }
    }
}
if ($parentFuncs.Count -eq 0) { $problems += 'could not read any FUNC priority bucket from the parent document' }

# --- compare ----------------------------------------------------------------------------
foreach ($id in ($detailPriorities.Keys | Sort-Object)) {
    if (-not $parentFuncs.ContainsKey($id)) {
        $problems += ($id + ' exists in the requirement detail table but the SRS parent never mentions it')
        continue
    }
    if ($parentFuncs[$id] -ne $detailPriorities[$id]) {
        $problems += ($id + ' is ' + $detailPriorities[$id] + ' in the detail table but ' + $parentFuncs[$id] + ' in the parent priority summary')
    }
}
foreach ($id in ($parentFuncs.Keys | Sort-Object)) {
    if (-not $detailPriorities.ContainsKey($id)) {
        $problems += ($id + ' is listed in the SRS parent priority summary but does not exist in the requirement detail table')
    }
}

Write-Host ('requirement parent consistency check: ' + $detailPriorities.Count + ' FUNC row(s) compared against the parent summary')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' parent/detail mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update docs/需求文档/需求文档-2026-12-05.md so it covers every FUNC in the detail table with the same priority.'
    exit 1
}
Write-Host 'OK: the SRS parent and the requirement detail table agree on every functional requirement'
exit 0
