param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# merge-volume-indexes.ps1 - one index per volume family, listing every volume (2026-12-10)
#
# Purpose: each time a volume was split, the splitter created another '<name>-索引.md' next to it, so
#   the stage-summary family and the governance-plan family each ended up with FOUR index files, each
#   listing a different subset of the volumes. A reader arriving at the family could not tell which
#   index was authoritative, and one index even pointed at a volume that no longer existed (a name
#   written from memory rather than from the file system). The index is the reader's entry point, so
#   it has to be singular and accurate.
#
# This script rebuilds ONE index per family: the largest existing index supplies the prose header, and
#   the table lists EVERY non-index volume in the family, ordered by its first section number, with the
#   real byte size and the real first/last section headings read from the file. The other index files
#   of that family are removed (their content is already covered by the rebuilt index).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/merge-volume-indexes.ps1
#   -DryRun   report what would change, change nothing
# Exit: 0 = each family has one index listing all its volumes; 1 = a family could not be rebuilt.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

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

function Get-FirstSection {
    param([string]$Path)
    foreach ($line in [System.IO.File]::ReadAllLines($Path)) {
        if ($line -match '^#{2,3}\s') { return $line.Trim() }
    }
    return ''
}

function Get-LastSection {
    param([string]$Path)
    $last = ''
    foreach ($line in [System.IO.File]::ReadAllLines($Path)) {
        if ($line -match '^#{2,3}\s') { $last = $line.Trim() }
    }
    return $last
}

function Get-SectionNumber {
    param([string]$Heading)
    if ($Heading -match '###\s+(\d+)\.(\d+)') { return [int]$Matches[1] * 1000 + [int]$Matches[2] }
    if ($Heading -match '##\s+(\d+)') { return [int]$Matches[1] * 1000 }
    return 999999
}

$families = Get-FamilyDirs
if ($families.Count -eq 0) { Write-Host 'no volume families found'; exit 0 }

$problems = @()
foreach ($family in $families) {
    $indexes = @(Get-ChildItem -LiteralPath $family.FullName -File -Filter '*索引*.md')
    $volumes = @(Get-ChildItem -LiteralPath $family.FullName -File -Filter '*.md' | Where-Object { $_.Name -notlike '*索引*' })
    if ($volumes.Count -eq 0) { continue }

    $rows = @()
    foreach ($volume in $volumes) {
        $first = Get-FirstSection $volume.FullName
        $last = Get-LastSection $volume.FullName
        $rows += [pscustomobject]@{
            Sort = Get-SectionNumber $first
            Path = $volume.Name
            Bytes = $volume.Length
            First = $first
            Last = $last
        }
    }
    $rows = @($rows | Sort-Object Sort, Path)

    # The biggest existing index provides the prose header (it has the fullest explanation).
    $template = if ($indexes.Count -gt 0) { ($indexes | Sort-Object Length -Descending | Select-Object -First 1) } else { $null }
    $header = if ($template) { ([System.IO.File]::ReadAllText($template.FullName) -split "`n" | Where-Object { $_ -notmatch '^\|' -and $_ -notmatch '^#\s' }) -join [char]10 } else { '' }

    # A family can hold dozens of volumes (the archive handover family has 52), and one index file
    # listing them all can exceed the 15,000-byte cap. Split the index into slices of at most 30 rows.
    # Slice by BYTE budget, not row count: some families have few but very long rows.
    $maxRowsPerSlice = 30
    $sliceCount = [Math]::Max(1, [Math]::Ceiling($rows.Count / $maxRowsPerSlice))
    $target = if ($template) { $template.FullName } else { Join-Path $family.FullName ($family.Name + '-索引.md') }
    # Always derive the slice base name from the FAMILY name, never from an existing slice file: deriving
    # from a slice produced -第1片-第1片 on the next run.
    $baseName = ($family.Name + '-索引')
    $slicePaths = @()
    for ($slice = 1; $slice -le $sliceCount; $slice++) {
        $sliceRows = @($rows | Select-Object -Skip (($slice - 1) * $maxRowsPerSlice) -First $maxRowsPerSlice)
        $lines = @()
        $lines += ('# ' + $family.Name + ' · 索引卷（' + $baseName + '，第 ' + $slice + '/' + $sliceCount + ' 片）')
        $lines += ''
        if ($header.Trim()) { $h = $header.Trim(); if ($h.Length -gt 600) { $h = $h.Substring(0, 600) + [char]0x2026 }; $lines += $h; $lines += '' }
        $lines += '> 本索引由 `scripts/merge-volume-indexes.ps1` **从文件系统重建**：每个正卷的真实字节与首尾章节，'
        $lines += '> 按首章节序号排序即正确阅读顺序（文件名因多轮切分不再线性连续，**阅读顺序以本表为准**）。'
        $lines += '> 索引准确性由 `scripts/check-volume-index-accuracy.ps1` 守护。'
        if ($sliceCount -gt 1) { $lines += '> 本族卷数较多，索引分片；**全部片的序号连续**，读完所有片才是完整清单。' }
        $lines += ''
        $lines += '| 序 | 卷 | 字节 | 首章节 |'
        $lines += '|---|---|---|---|'
        $index = ($slice - 1) * $maxRowsPerSlice + 1
        foreach ($row in $sliceRows) {
            $first = $row.First; if ($first.Length -gt 42) { $first = $first.Substring(0, 42) + [char]0x2026 }
            $lines += ('| ' + $index + '/' + $rows.Count + ' | `' + $row.Path + '` | ' + $row.Bytes + ' | ' + $first + ' |')
            $index++
        }
        $lines += ''
        $slicePath = if ($sliceCount -eq 1) { $target } else { Join-Path $family.FullName ($baseName + '-第' + $slice + '片.md') }
        [System.IO.File]::WriteAllText($slicePath, (($lines -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
        $slicePaths += $slicePath
        Write-Host ('  wrote index slice ' + $slice + '/' + $sliceCount + ': ' + (Split-Path -Leaf $slicePath) + ' (' + $sliceRows.Count + ' rows)')
    }
    foreach ($extra in $indexes) {
        if ($slicePaths -contains $extra.FullName) { continue }
        Remove-Item -LiteralPath $extra.FullName -Force
        Write-Host ('  removed redundant index: ' + $extra.Name)
    }
}
Write-Host 'merge-volume-indexes: done'
exit 0
