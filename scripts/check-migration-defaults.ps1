#!/usr/bin/env pwsh
# check-migration-defaults.ps1 — 迁移脚本 DDL DEFAULT 与登记卷逐项对账（2026-12-09 立）
#
# 背景：《数据库迁移序列定稿》§5.1 声明「必须在本文档登记每处的默认值与含义」，
#       但该登记曾长期与脚本脱节（文档写 5 处、脚本实际 12+ 处，且 V12-V15 未登记）——
#       文档漂移靠人读必漏，故建本机检：迁移脚本里每一处 DDL DEFAULT 都必须能在登记卷找到对应行。
#
# 用法：pwsh -File scripts/check-migration-defaults.ps1
# 返回：exit 0 = 逐项对账一致；exit 1 = 有遗漏/多余/取值不符（逐条列出差异）。
#
# 口径：
#   - 只认 **DDL 列定义**里的 DEFAULT（CREATE TABLE 的列行、ALTER TABLE ADD COLUMN 的列行）；
#     INSERT 种子行里的 'DEFAULT' 文本不是列默认值，不计（否则噪声淹没真差异）。
#   - 登记卷每行格式：`| N | V<版本> | `表.列` | `DEFAULT值` | 含义 |`。
#   - 比对键 = 版本 + 表 + 列；取值比对忽略末尾分号与逗号。

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$migrationDir = Join-Path $root 'server\src\main\resources\db\migration'
$ledgerPath = Join-Path $root 'docs\方案文档\数据库迁移序列-默认值登记卷.md'

if (-not (Test-Path -LiteralPath $migrationDir -PathType Container)) { throw "迁移目录不存在：$migrationDir" }
if (-not (Test-Path -LiteralPath $ledgerPath -PathType Leaf)) { throw "登记卷不存在：$ledgerPath" }

# ---- 1. 解析迁移脚本里的 DDL 列默认值 ----
$actual = @{}
foreach ($file in Get-ChildItem -LiteralPath $migrationDir -File | Sort-Object Name) {
    $versionMatch = [regex]::Match($file.Name, '^V(\d+)')
    if (-not $versionMatch.Success) { continue }
    $version = "V$($versionMatch.Groups[1].Value)"
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    $currentTable = ''
    foreach ($line in $lines) {
        $text = $line.Trim()
        if ($text -match '^--') { continue }
        if ($text -match '(?i)^CREATE TABLE\s+(\w+)') { $currentTable = $matches[1]; continue }
        if ($text -match '(?i)^ALTER TABLE\s+(\w+)\s+ADD COLUMN\s+(\w+)(.*)$') {
            $table = $matches[1]; $column = $matches[2]; $rest = $matches[3]
            if ($rest -match '(?i)\bDEFAULT\s+([^\s,]+)') {
                $actual["$version|$table|$column"] = $matches[1].TrimEnd(';', ',')
            }
            continue
        }
        # CREATE TABLE 内的列定义行：列名 + 类型 + DEFAULT 值
        if ($currentTable -ne '' -and $text -match '(?i)^(\w+)\s+\S+.*?\bDEFAULT\s+([^\s,]+)') {
            $column = $matches[1]; $value = $matches[2].TrimEnd(';', ',')
            $actual["$version|$currentTable|$column"] = $value
        }
    }
}

# ---- 2. 解析登记卷的表格行 ----
$ledger = @{}
foreach ($line in [System.IO.File]::ReadAllLines($ledgerPath)) {
    if ($line -match '^\s*\|\s*(\d+)\s*\|\s*(V\d+)\s*\|\s*`([^`]+)`\s*\|\s*`([^`]+)`\s*\|') {
        $number = [int]$matches[1]; $version = $matches[2]; $columnPath = $matches[3]; $value = $matches[4].TrimEnd(';', ',')
        $parts = $columnPath -split '\.'
        if ($parts.Count -ne 2) { throw "登记卷第 $number 行列路径格式异常：$columnPath" }
        $ledger["$version|$($parts[0])|$($parts[1])"] = $value
    }
}

# ---- 3. 逐项对账 ----
# 口径：只对账**最终仍存在**的列——被后续迁移删除的表（如 V13 建、V15 删的组合表）
#       其 DEFAULT 已随表消失，不属「现行默认值」，登记卷也无须列（登记卷只登记活着的列）。
$droppedTables = @{
    'muse_combo'      = 'V15 删除（组合功能下线）'
    'muse_combo_slot' = 'V15 删除（组合功能下线）'
}
$problems = @()
foreach ($key in ($actual.Keys | Sort-Object)) {
    $parts = $key -split '\|'
    if ($parts.Count -eq 3 -and $droppedTables.ContainsKey($parts[1])) { continue }
    if (-not $ledger.ContainsKey($key)) {
        $problems += "未登记：$key DEFAULT $($actual[$key])"
    }
    elseif ($ledger[$key] -ne $actual[$key]) {
        $problems += "取值不符：$key 登记=$($ledger[$key]) 实际=$($actual[$key])"
    }
}
foreach ($key in ($ledger.Keys | Sort-Object)) {
    if (-not $actual.ContainsKey($key)) {
        $problems += "登记多余（脚本中无此列）：$key DEFAULT $($ledger[$key])"
    }
}

if ($problems.Count -gt 0) {
    Write-Host "DDL DEFAULT 登记对账失败：$($problems.Count) 项差异"
    foreach ($problem in $problems) { Write-Host "  - $problem" }
    exit 1
}

Write-Host "DDL DEFAULT 登记对账通过：迁移脚本 $($actual.Count) 处 = 登记卷 $($ledger.Count) 处，逐项一致"
exit 0
