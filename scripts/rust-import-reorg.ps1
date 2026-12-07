#!/usr/bin/env pwsh
# rust-import-reorg.ps1 — Rust 多模块拆分的 import 自动重排（拆模块 SOP 最后一步）
#
# 背景：把函数从母文件搬到子模块后，glob import 不转发（use crate::ui::*; 的项
# 不能再被二次 import），兄弟模块的 use crate::ui::{...} 会大面积 E0603。
# 本脚本按「项的定义所在模块」重建所有 use crate::<mod>::{...} 行。
#
# 用法（在 crate 根或任意目录）：
#   pwsh -File scripts/rust-import-reorg.ps1 [-Src apps/desktop/src]
#
# 前置：先编译一遍拿到错误清单；脚本处理 import 归属，不修可见性/缺 use（那两步按 SOP 手工）。

param([string]$Src = "apps/desktop/src")

$ErrorActionPreference = "Stop"
# 1) 定义索引：每个 pub(crate) 项定义在哪个模块
$defHome = @{}
Get-ChildItem "$Src/*.rs" | ForEach-Object {
    $mod = $_.BaseName
    foreach ($line in Get-Content $_.FullName -Encoding utf8) {
        if ($line -match "^pub(crate)s+(?:fn|const|static|struct|enum|type)s+(w+)") { $defHome[$matches[1]] = $mod }
    }
}
# 2) 重排每个模块的 use crate::<mod>::{...}
Get-ChildItem "$Src/*.rs" | ForEach-Object {
    $path = $_.FullName
    $lines = Get-Content $path -Encoding utf8
    $out = foreach ($line in $lines) {
        if ($line -match "^use crate::(w+)(?:::(w+))?::{([^}]+)};$") {
            $declared = if ($matches[2]) { $matches[2] } else { $matches[1] }
            $items = $matches[3] -split "," | ForEach-Object { $_.Trim() } | Where-Object { $_ }
            $groups = @{}
            foreach ($it in $items) { $h = if ($defHome.ContainsKey($it)) { $defHome[$it] } else { "ui" }; if (-not $groups.ContainsKey($h)) { $groups[$h] = @() }; $groups[$h] += $it }
            if ($groups.Count -eq 1 -and $groups.ContainsKey($declared)) { $line; continue }
            foreach ($h in ($groups.Keys | Sort-Object)) {
                $list = ($groups[$h] -join ", ")
                if ($h -eq "ui") { "use crate::ui::{${list}};" } else { "use crate::${h}::{${list}};" }
            }
        } else { $line }
    }
    # 保留原文件的首尾特征：BOM 有无 + 是否以换行结尾（避免整文件假 diff）
    # 注意：ReadAllText 会剥 BOM，必须读字节判断（EF BB BF）
    $bytes = [System.IO.File]::ReadAllBytes($path)
    $hadBom = ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF)
    $tail = $bytes[$bytes.Length - 1]
    $endsNl = ($tail -eq 0x0A)
    $text = ($out -join "`r`n")
    if ($endsNl) { $text += "`r`n" }
    $enc = New-Object System.Text.UTF8Encoding($hadBom)
    [System.IO.File]::WriteAllText($path, $text, $enc)
    Write-Host "reorged: $($_.Name)"
}
Write-Host "done. remember: glob does not re-export; single-item and path-call forms need manual grep."
