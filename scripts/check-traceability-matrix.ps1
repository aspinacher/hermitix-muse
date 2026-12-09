# check-traceability-matrix.ps1 - the prototype traceability matrix must cover every FUNC requirement (2026-12-09)
#
# Purpose: the prototype carries a "requirement traceability matrix" (原型元素 → 需求), but it was
#   never checked against the requirement list, so it silently drifted: the explicit-negative-
#   feedback feature landed in the product without any FUNC number (implementation ahead of the
#   requirement doc = no traceability), and two newer UI elements were missing from the matrix.
#   This check derives the FUNC set from the requirement doc and asserts the matrix mentions all
#   of them, so a new FUNC cannot land without a traceable prototype element.
#
# Usage: pwsh -File scripts/check-traceability-matrix.ps1
# Exit: 0 = every FUNC requirement is referenced by the matrix; 1 = N missing FUNC numbers listed.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$requirementsPath = Join-Path $root 'docs\需求文档\需求描述明细-2026-12-07.md'
$prototypePath = Join-Path $root 'docs\原型设计\原型设计-2026-12-05.md'

foreach ($path in @($requirementsPath, $prototypePath)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        Write-Host ('FAILED: 文件不存在 ' + $path)
        exit 1
    }
}

$requirements = [System.IO.File]::ReadAllText($requirementsPath)
$prototype = [System.IO.File]::ReadAllText($prototypePath)

# FUNC 编号集合以**需求明细表**为准（需求是事实源）。
$funcIds = [regex]::Matches($requirements, '\bFUNC-[0-9]{2}\b') | ForEach-Object { $_.Value } | Sort-Object -Unique

# 矩阵段：从「需求追溯矩阵」标题到下一个二级标题为止。
$matrixMatch = [regex]::Match($prototype, '(?s)## 11\..*?(?=\r?\n## |\z)')
if (-not $matrixMatch.Success) {
    Write-Host 'FAILED: 原型文档中找不到「## 11. 需求追溯矩阵」段落'
    exit 1
}
$matrix = $matrixMatch.Value

# 矩阵里同一格的编号用**连写简写**（如 FUNC-07/08/01），故不能逐个精确匹配——
# 先把每处 FUNC-NN(/NN)* 展开成完整编号集合，再比对。
$referenced = New-Object System.Collections.Generic.HashSet[string]
foreach ($match in [regex]::Matches($matrix, 'FUNC-([0-9]{2}(?:/[0-9]{2})*)')) {
    foreach ($part in ($match.Groups[1].Value -split '/')) {
        [void]$referenced.Add('FUNC-' + $part)
    }
}

$missing = @()
foreach ($funcId in $funcIds) {
    if (-not $referenced.Contains($funcId)) { $missing += $funcId }
}

Write-Host ('traceability matrix check: ' + $funcIds.Count + ' FUNC requirement(s) found in the requirement doc')
if ($missing.Count -gt 0) {
    Write-Host ('FAILED: ' + $missing.Count + ' FUNC requirement(s) are not referenced by the prototype traceability matrix')
    foreach ($id in $missing) { Write-Host ('  - ' + $id + ' 未出现在原型需求追溯矩阵中') }
    exit 1
}
Write-Host 'OK: every FUNC requirement is traced to a prototype element'
exit 0