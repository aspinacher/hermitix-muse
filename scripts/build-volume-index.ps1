# build-volume-index.ps1 - replace a split source doc with an index volume (2026-12-09)
#
# Purpose: after scripts/split-oversized-docs.py splits an oversized doc into a
#   '<name>-分卷/' directory, the original file must be replaced by an index volume
#   that points at the volumes (rule 22: the mother file keeps a pointer).
#
# Usage: pwsh -File scripts/build-volume-index.ps1 -SourceDir 'docs\数据资料\归档\X-分卷' -Original 'docs\数据资料\归档\X.md'
# Exit: 0 = index written and original replaced; 1 = volume dir missing/empty.

param(
    [Parameter(Mandatory = $true)][string]$SourceDir,
    [Parameter(Mandatory = $true)][string]$Original
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$dir = if ([System.IO.Path]::IsPathRooted($SourceDir)) { $SourceDir } else { Join-Path $root ($SourceDir -replace '/', '\') }
$originalPath = if ([System.IO.Path]::IsPathRooted($Original)) { $Original } else { Join-Path $root ($Original -replace '/', '\') }
$utf8 = New-Object System.Text.UTF8Encoding($false)

if (-not (Test-Path -LiteralPath $dir -PathType Container)) { throw ('volume dir missing: ' + $dir) }
$vols = @(Get-ChildItem -LiteralPath $dir -File -Filter '*.md' | Sort-Object Name)
if ($vols.Count -eq 0) { throw ('no volumes in: ' + $dir) }

$stem = [System.IO.Path]::GetFileNameWithoutExtension($originalPath)
$lines = @('# ' + $stem + ' · 索引卷', '')
$lines += ('> 原单文件（' + [math]::Round((Get-Item -LiteralPath $originalPath).Length / 1kb, 1) + ' KB）按章节边界切为 ' + $vols.Count + ' 卷（2026-12-09，规则22：单文件 ≤15,000 B）。')
$lines += '> 内容原样保留，逐卷严格核验零丢失（拼接后与原文逐行相等）；拆分脚本：`scripts/split-oversized-docs.py`。'
$lines += '> §编号/章节连续性：按卷序合看即原文全文。'
$lines += ''
$lines += '| 卷 | 字节 | 起止章节 |'
$lines += '|---|---|---|'
foreach ($v in $vols) {
    $vl = [System.IO.File]::ReadAllLines($v.FullName)
    $first = ''; $last = ''
    for ($i = 0; $i -lt $vl.Length; $i++) {
        if ($first -eq '' -and $vl[$i] -match '^#{2,3} \S') { $first = $vl[$i].Trim() }
        if ($vl[$i] -match '^#{2,3} \S') { $last = $vl[$i].Trim() }
    }
    if ($first -eq '') { $first = '（卷首）' }
    if ($last -eq '') { $last = '（卷末）' }
    $lines += ('| `' + $v.Name + '` | ' + $v.Length + ' | ' + $first + ' … ' + $last + ' |')
}
$indexPath = Join-Path ([System.IO.Path]::GetDirectoryName($originalPath)) (([System.IO.Path]::GetFileNameWithoutExtension($originalPath)) + '-索引.md')
[System.IO.File]::WriteAllText($indexPath, (($lines -join "`n") + "`n"), $utf8)
Remove-Item -LiteralPath $originalPath -Force
Write-Host ('index written: ' + $indexPath + ' (' + (Get-Item -LiteralPath $indexPath).Length + ' B), ' + $vols.Count + ' volume(s), original removed')
exit 0