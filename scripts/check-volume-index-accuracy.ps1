param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-volume-index-accuracy.ps1 - every volume index must match the file system exactly (2026-12-10)
#
# Purpose: evals reports and the governance documents point at volume families; the index is the reader's
#   entry point into a split family. A first audit (2026-12-10) found the indexes healthy but UNGUARDED:
#   the runbook claimed one index per family while the stage-summary and governance families each had
#   FOUR, and one index even pointed at a volume that no longer existed (a name written from memory).
#   scripts/merge-volume-indexes.ps1 rebuilds the indexes from the file system; this check keeps them true:
#   * every volume an index lists must exist;
#   * every non-index volume in a family must be listed by some index;
#   * the byte size an index states must equal the file's real size;
#   * a family may have several index SLICES (the archive handover family holds 52 volumes, which cannot
#     fit into one 15,000-byte index), but the slices must together list every volume exactly once and no
#     slice may exceed the 30-row limit the generator uses.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-volume-index-accuracy.ps1
# Exit: 0 = every volume index matches the file system; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Get-FamilyDirs {
    $families = @()
    foreach ($name in @('开发交接-分卷', 'CHANGELOG-分卷')) {
        $path = Join-Path $root $name
        if (Test-Path -LiteralPath $path -PathType Container) { $families += Get-Item -LiteralPath $path }
    }
    foreach ($base in @('docs\交付成果', 'docs\方案文档', 'docs\需求文档', 'docs\原型设计', 'docs\数据资料', 'docs\评审记录')) {
        $path = Join-Path $root $base
        if (-not (Test-Path -LiteralPath $path -PathType Container)) { continue }
        foreach ($dir in (Get-ChildItem -LiteralPath $path -Recurse -Directory | Where-Object { $_.Name -like '*分卷*' })) {
            $families += $dir
        }
    }
    return @($families | Sort-Object FullName -Unique)
}

$families = Get-FamilyDirs
$listedVolumes = New-Object System.Collections.Generic.HashSet[string]
$indexCount = 0
foreach ($family in $families) {
    $indexes = @(Get-ChildItem -LiteralPath $family.FullName -File -Filter '*索引*.md')
    $volumes = @(Get-ChildItem -LiteralPath $family.FullName -File -Filter '*.md' | Where-Object { $_.Name -notlike '*索引*' })
    if ($indexes.Count -eq 0 -and $volumes.Count -eq 0) { continue }
    $indexCount += $indexes.Count

    if ($indexes.Count -eq 0) {
        $problems += ('volume family has no index: ' + $family.FullName.Replace($root + '\', ''))
    }

    $sliceRowsTotal = 0
    foreach ($index in $indexes) {
        $text = [System.IO.File]::ReadAllText($index.FullName)
        $rows = @([regex]::Matches($text, '(?m)^\|\s*\d+/\d+\s*\|'))
        $sliceRowsTotal += $rows.Count
        if ($rows.Count -gt 30) {
            $problems += ('index slice has more than 30 rows: ' + $index.Name + ' (' + $rows.Count + ' rows)')
        }
        foreach ($match in [regex]::Matches($text, '\|\s*`([^`]+\.md)`\s*\|\s*(\d+)\s*\|')) {
            $name = $match.Groups[1].Value
            $stated = [int]$match.Groups[2].Value
            $volumePath = Join-Path $family.FullName $name
            $listedVolumes.Add($family.FullName + '|' + $name) | Out-Null
            if (-not (Test-Path -LiteralPath $volumePath -PathType Leaf)) {
                $problems += ('index lists a volume that does not exist: ' + $index.Name + ' -> ' + $name)
                continue
            }
            $real = (Get-Item -LiteralPath $volumePath).Length
            if ($real -ne $stated) {
                $problems += ('index states ' + $stated + ' bytes for ' + $name + ' but the file is ' + $real + ' bytes (' + $index.Name + ')')
            }
        }
    }

    if ($sliceRowsTotal -ne $volumes.Count) {
        $problems += ('index slices list ' + $sliceRowsTotal + ' rows but the family holds ' + $volumes.Count + ' volumes (' + $family.FullName.Replace($root + '\', '') + ')')
    }
    foreach ($volume in $volumes) {
        if (-not $listedVolumes.Contains($family.FullName + '|' + $volume.Name)) {
            $problems += ('volume is not listed by any index: ' + $family.FullName.Replace($root + '\', '') + ' -> ' + $volume.Name)
        }
    }
}

Write-Host ('volume index accuracy check: ' + $families.Count + ' volume famil(y/ies), ' + $indexCount + ' index file(s) verified against the file system')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' index mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: run scripts/merge-volume-indexes.ps1 to rebuild the indexes from the file system.'
    exit 1
}
Write-Host 'OK: every volume index matches the file system'
exit 0
