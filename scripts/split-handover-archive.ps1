# split-handover-archive.ps1 - split oversized handover archive volumes by section (2026-12-09)
#
# Purpose: rule 22 caps every doc at 15,000 UTF-8 bytes. The archive volume
#   docs/data-archive/handover-1-164.md was ~490 KB (one file, 158 top sections).
#   This script splits it into volumes of at most $MaxBytes per file, keeping each
#   top-level section intact, and writes an index volume with pointers.
#
# Usage: pwsh -File scripts/split-handover-archive.ps1
# Exit: 0 = all volumes within the cap; 1 = a section is larger than the cap (needs manual split).
#
# Safety: refuses to overwrite existing volumes; writes to a fresh directory first.

param(
    [int]$MaxBytes = 12000,
    [string]$Source = 'docs\数据资料\归档\交接记录-§1-§164.md',
    [string]$TargetDir = 'docs\数据资料\归档\交接记录-§1-§164-分卷',
    [string]$NamePattern = '交接记录-§1-§164-卷{0:d2}.md',
    [string]$TitlePrefix = '交接记录归档',
    [string]$PointerNote = '2026-12-09：本文件按章节边界切为 {0} 卷（规则22：单文件 ≤15,000 B），原单文件由索引卷取代。'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$source = Join-Path $root $Source
$targetDir = Join-Path $root $TargetDir

if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "source missing: $source" }
if (Test-Path -LiteralPath $targetDir) { throw "target dir exists (refusing to overwrite): $targetDir" }

$lines = [System.IO.File]::ReadAllLines($source)
$utf8 = New-Object System.Text.UTF8Encoding($false)

# Section boundaries: prefer '## <number>.' top-level sections; when one section is still
# too large, fall back to its '### ' subsections so a single huge section can still be split.
$boundaries = @()
for ($i = 0; $i -lt $lines.Length; $i++) {
    if ($lines[$i] -match '^#{2,3} \d') { $boundaries += $i }
}
if ($boundaries.Count -eq 0) { throw 'no top-level sections found' }

# Expand boundaries with subsections of oversized top-level sections.
$expanded = @()
for ($idx = 0; $idx -lt $boundaries.Count; $idx++) {
    $start = $boundaries[$idx]
    $end = if ($idx + 1 -lt $boundaries.Count) { $boundaries[$idx + 1] - 1 } else { $lines.Length - 1 }
    $sectionBytes = $utf8.GetByteCount(($lines[$start..$end] -join "`n"))
    if ($sectionBytes -le $MaxBytes) {
        $expanded += $start
        continue
    }
    $subs = @()
    for ($i = $start + 1; $i -le $end; $i++) {
        if ($lines[$i] -match '^#{3,} ') { $subs += $i }
    }
    if ($subs.Count -eq 0) {
        throw ('section at line ' + ($start + 1) + ' is ' + $sectionBytes + ' bytes > cap ' + $MaxBytes + ' and has no ### subsection to split at')
    }
    $expanded += $start
    for ($s = 0; $s -lt $subs.Count; $s++) {
        if ($s -eq 0) { continue }
        $expanded += $subs[$s]
    }
}
$boundaries = $expanded

# The preamble (lines before the first top-level section) belongs to volume 1.
$preambleEnd = $boundaries[0]

# Group sections into volumes under the byte cap.
$groups = @()
$current = @()
$currentBytes = 0
foreach ($start in $boundaries) {
    $next = $null
    $idx = [array]::IndexOf($boundaries, $start)
    if ($idx + 1 -lt $boundaries.Count) { $next = $boundaries[$idx + 1] - 1 } else { $next = $lines.Length - 1 }
    $sectionBytes = $utf8.GetByteCount(($lines[$start..$next] -join "`n"))
    if ($sectionBytes -gt $MaxBytes) {
        throw ('section at line ' + ($start + 1) + ' is ' + $sectionBytes + ' bytes > cap ' + $MaxBytes + ' (needs manual split)')
    }
    if ($currentBytes + $sectionBytes -gt $MaxBytes -and $current.Count -gt 0) {
        $groups += ,$current
        $current = @()
        $currentBytes = 0
    }
    $current += ,@($start, $next)
    $currentBytes += $sectionBytes
}
if ($current.Count -gt 0) { $groups += ,$current }

New-Item -ItemType Directory -Path $targetDir | Out-Null

$index = @()
for ($g = 0; $g -lt $groups.Count; $g++) {
    $parts = @()
    foreach ($range in $groups[$g]) { $parts += ,$range }
    $first = $parts[0][0]
    $last = $parts[$parts.Count - 1][1]
    if ($g -eq 0) { $first = 0 }
    $firstTitle = $lines[$first].Trim()
    $lastTitle = $lines[$last].Trim()
    $name = $NamePattern -f ($g + 1)
    $path = Join-Path $targetDir $name
    $headerLines = @(
        ('# ' + $firstTitle + '（归档分卷 ' + ($g + 1) + '/' + $groups.Count + '）'),
        '',
        '> 自 `docs/数据资料/归档/交接记录-§1-§164.md` 迁出（2026-12-09，规则22：单文件 ≤15,000 B）。',
        '> §编号连续性：与同目录其他卷合看；原文件内容原样保留，仅按章节边界切分。',
        ''
    )
    $body = ($lines[$first..$last] -join "`n")
    [System.IO.File]::WriteAllText($path, (($headerLines -join "`n") + $body), $utf8)
    $bytes = (Get-Item -LiteralPath $path).Length
    $index += [pscustomobject]@{ File = $name; Bytes = $bytes; First = $firstTitle; Last = $lastTitle }
}

Write-Host ('split ' + $groups.Count + ' volume(s), max bytes cap ' + $MaxBytes)
foreach ($item in $index) { Write-Host ('  ' + $item.File + '  ' + $item.Bytes + ' B  ' + $item.First + ' .. ' + $item.Last) }

$over = @($index | Where-Object { $_.Bytes -gt $MaxBytes })
if ($over.Count -gt 0) {
    Write-Host ('FAILED: ' + $over.Count + ' volume(s) exceed cap')
    exit 1
}
Write-Host 'OK: every volume within cap'
exit 0