param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-volume-index-accuracy.ps1 - every volume index must match the file system exactly (2026-12-10)
#
# Purpose: the index is the reader's entry point into a split-volume family, and two incidents in one
#   session showed how easily it drifts: one index pointed at a volume that no longer existed (a name
#   written from memory rather than from disk), and one family had FOUR index files, each listing a
#   different subset, so a reader could not tell which was authoritative. The archive area had 18 volume
#   families with NO index at all. Merging them (scripts/merge-volume-indexes.ps1) fixed the shape;
#   this check keeps it true:
#     1. every volume path an index lists must exist;
#     2. every non-index volume in a family must be listed by some index;
#     3. the byte size an index states must equal the file's real size;
#     4. a family may have at most ONE index file.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-volume-index-accuracy.ps1
# Exit: 0 = all indexes match the file system; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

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

$problems = @()
$listedVolumes = New-Object System.Collections.Generic.HashSet[string]
$indexCount = 0
foreach ($family in @($families | Sort-Object FullName -Unique)) {
    $indexes = @(Get-ChildItem -LiteralPath $family.FullName -File -Filter '*索引.md')
    $volumes = @(Get-ChildItem -LiteralPath $family.FullName -File -Filter '*.md' | Where-Object { $_.Name -notlike '*索引.md' })
    if ($indexes.Count -eq 0 -and $volumes.Count -eq 0) { continue }
    $indexCount += $indexes.Count

    # Rule 4: one index per family.
    if ($indexes.Count -gt 1) {
        $problems += ('volume family has ' + $indexes.Count + ' index files (expected 1): ' + $family.FullName.Replace($root + '\', '') + ' -> ' + (($indexes | ForEach-Object { $_.Name }) -join ', '))
    }

    foreach ($index in $indexes) {
        $text = [System.IO.File]::ReadAllText($index.FullName)
        # Rules 1 and 3: every listed volume must exist and its stated size must be right.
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

    # Rule 2: every volume in the family must be listed by some index.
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
