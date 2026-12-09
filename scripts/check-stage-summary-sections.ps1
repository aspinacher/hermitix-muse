# check-stage-summary-sections.ps1 - stage summaries must carry the five mandatory sections (2026-12-09)
#
# Purpose: rule 6 requires every stage summary to contain five sections -- what was done / pitfalls /
#   reusable practices / environment-and-tool facts / pending Q items and the next first action --
#   because the memory review task distills candidate memories from exactly those five. The summaries
#   in this repo had only the first three (sections 1.x/2.x/3.x): sections 4 and 5 were MISSING and
#   nothing noticed, because no check looked for them.
#
# Usage: pwsh -File scripts/check-stage-summary-sections.ps1
# Exit: 0 = every summary file contains all five sections; 1 = N missing sections listed.
#
# Scope: the stage-summary family under docs/交付成果/ (including split volumes and indexes are
#   treated as one logical document family: a section may live in ANY file of the family).

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$summaryRoot = Join-Path $root 'docs\交付成果'

if (-not (Test-Path -LiteralPath $summaryRoot -PathType Container)) {
    Write-Host ('FAILED: 阶段总结目录不存在 ' + $summaryRoot)
    exit 1
}

# 五个必备部分：按标题关键词识别（允许 4.20 / 5.20 这类带序号的小节）。
$required = [ordered]@{
    '做了什么' = '做了什么|本阶段做了什么|事项.*结果.*验收证据'
    '踩过的坑' = '踩过的坑|踩坑'
    '可复用做法' = '可复用做法'
    '环境与工具事实' = '环境与工具事实'
    '待确认项与下一步第一动作' = '待确认项.*下一步第一动作|Q 项.*下一步'
}

$files = Get-ChildItem -LiteralPath $summaryRoot -Recurse -File -Filter '*.md'
if ($files.Count -eq 0) {
    Write-Host 'FAILED: docs/交付成果 下没有任何阶段总结文件'
    exit 1
}

# 一族文件视为一份逻辑文档：把所有文件内容拼起来判五个部分是否齐全。
$family = New-Object System.Text.StringBuilder
foreach ($file in $files) {
    [void]$family.AppendLine([System.IO.File]::ReadAllText($file.FullName))
}
$text = $family.ToString()

$missing = @()
foreach ($entry in $required.GetEnumerator()) {
    if ($text -notmatch $entry.Value) { $missing += $entry.Key }
}

Write-Host ('stage summary check: ' + $files.Count + ' file(s) scanned as one logical document')
if ($missing.Count -gt 0) {
    Write-Host ('FAILED: ' + $missing.Count + ' mandatory section(s) missing')
    foreach ($item in $missing) { Write-Host ('  - 缺「' + $item + '」') }
    exit 1
}
Write-Host 'OK: stage summary carries all five mandatory sections'
exit 0