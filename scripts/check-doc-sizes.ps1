# check-doc-sizes.ps1 - enforce the 15,000 UTF-8 byte cap on EVERY doc, including archives (2026-12-09)
#
# Purpose: rule 22 caps docs/**/*.md at 15,000 UTF-8 bytes. Earlier checks only scanned live
#   docs, so the archive area kept 12 oversized files (15-84 KB) under an "archive exemption"
#   that was never a real decision. Those are now split into volumes with an index each.
#
# Usage: pwsh -File scripts/check-doc-sizes.ps1
#   -MaxBytes 15000   cap (default)
#   -Scope live|all    live = exclude archive and split-volume dirs; all = every docs/**/*.md
# Exit: 0 = every doc in scope is within the cap; 1 = N oversized files listed.
#
# Unit is UTF-8 BYTES (not character count): Chinese docs run 1.74-2.23 bytes per character,
# so a character-based check misses every Chinese-heavy oversized file.

param(
    [int]$MaxBytes = 15000,
    [ValidateSet('live', 'all')]
    [string]$Scope = 'all'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$docsRoot = Join-Path $root 'docs'
if (-not (Test-Path -LiteralPath $docsRoot -PathType Container)) { throw 'docs dir missing' }

$files = @(Get-ChildItem -LiteralPath $docsRoot -Recurse -File -Filter '*.md')
# 仓库内**所有** Markdown 都受规则22 约束（开发交接/CHANGELOG/README 等母文件也在上下文读取路径上）。
# 范围此前只到 docs/ 全树 + 根目录文件，漏掉了根目录下的**分卷目录**（开发交接-分卷/、CHANGELOG-分卷/）——
# 那里出现过 16.5 KB 的超限卷而机检报「全部达标」。故改为扫仓库全量 .md，排除生成目录。
# 排除：构建产物目录 + **工具自己的工作区**（.workbuddy/ 是外部工具的记忆库，不是本项目文档，
# 按清理边界原则不应由本会话改动；.workbuddy/memory/*.md 动辄 16-33 KB，但它们不在本项目版本控制内）。
$generatedDirs = @('target', 'node_modules', '.git', 'artifacts', '.tmp', '.workbuddy')
$repoDocs = @(Get-ChildItem -LiteralPath $root -Recurse -File -Filter '*.md' | Where-Object {
    $relative = $_.FullName.Replace($root + '\', '')
    $parts = $relative -split '\\'
    -not ($parts | Where-Object { $generatedDirs -contains $_ })
})
$files = @($repoDocs | Sort-Object FullName -Unique)
if ($Scope -eq 'live') {
    $files = $files | Where-Object { $_.FullName -notmatch '[\\/]归档[\\/]' -and $_.FullName -notmatch '[\\/]分卷[\\/]' }
}

$oversized = @()
foreach ($file in $files) {
    $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
    if ($bytes.Length -gt $MaxBytes) {
        $oversized += [pscustomobject]@{
            Path = $file.FullName.Replace($root + '\', '')
            Bytes = $bytes.Length
        }
    }
}

if ($oversized.Count -gt 0) {
    Write-Host ('oversized docs (' + $Scope + ' scope): ' + $oversized.Count + ' file(s) over ' + $MaxBytes + ' bytes')
    foreach ($item in ($oversized | Sort-Object Bytes -Descending)) {
        Write-Host ('  - ' + $item.Path + '  ' + $item.Bytes + ' B')
    }
    exit 1
}

Write-Host ('doc size check OK (' + $Scope + ' scope): ' + $files.Count + ' file(s) within ' + $MaxBytes + ' bytes')
exit 0