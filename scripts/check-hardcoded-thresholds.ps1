#!/usr/bin/env pwsh
# check-hardcoded-thresholds.ps1 — 业务阈值硬编码防漂移机检（2026-12-09 立）
#
# 背景：需求 QLT-03 / DAT-04 要求「业务配置以数据库为唯一事实源，改库即时生效」。
#       但客户端与服务端都出现过「服务端读库键、客户端写死同一个数字」的阈值双写
#       （独立审计 P1-7）：桌面端历史备注输入框写死 500 字，而服务端读 muse_setting
#       的 history.note.max.length——改库后桌面端仍按 500 截断。
#       人读必漏（值分散在多处、且「看起来合理」），故建机检：凡「应从库读」的业务阈值，
#       客户端代码里不得再出现对应硬编码字面量。
#
# 用法：pwsh -File scripts/check-hardcoded-thresholds.ps1
# 返回：exit 0 = 无硬编码残留；exit 1 = 有残留（逐条列出文件与行号）。
#
# 口径：
#   - 只检查**客户端**（apps/desktop + crates）——服务端允许 Java 常量当**临时兜底**，
#     但同一阈值必须同时有库键来源（本机检只管客户端侧的「双写」）。
#   - 排除注释与字符串常量（避免把「最多 500 字」这类提示文案误判）。
#   - 新增规则时在 $rules 里加一条：键名 → 客户端期望的字面量 → 受影响文件。

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

# 规则表：业务阈值键 → 客户端不得硬编码的默认字面量 → 受影响的客户端文件（相对路径）。
$rules = @(
    [pscustomobject]@{
        Key = 'history.note.max.length'
        Literal = '500'
        Files = @('apps/desktop/src/history_window.rs')
        Why = '历史备注上限：服务端读 muse_setting 的 history.note.max.length；客户端写死 500 会导致改库不生效（审计 P1-7）。'
    },
    [pscustomobject]@{
        Key = 'material.archive.field.max.length'
        Literal = '500'
        Files = @('apps/desktop/src/library_window.rs')
        Why = '词条档案单字段上限：服务端读 muse_setting 的 material.archive.field.max.length（V16）；客户端写死 500 会导致改库不生效（审计 P1-7）。'
    }
)

$problems = @()
foreach ($rule in $rules) {
    foreach ($relative in $rule.Files) {
        $path = Join-Path $root ($relative -replace '/', '\')
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
        $lines = [System.IO.File]::ReadAllLines($path)
        for ($index = 0; $index -lt $lines.Length; $index++) {
            $line = $lines[$index]
            $trimmed = $line.Trim()
            # 跳过纯注释行与字符串字面量所在行（提示文案不算硬编码）。
            if ($trimmed.StartsWith('//') -or $trimmed.StartsWith('*') -or $trimmed.StartsWith('/*')) { continue }
            if ($trimmed -match '"' -and $trimmed -notmatch '=') { continue }
            # 命中条件：出现该字面量且不是通过 limits/settings 读取（形如 set_max_length(500)）。
            if ($trimmed -match ('(?<![\d.])' + [regex]::Escape($rule.Literal) + '(?![\d.])') -and
                $trimmed -match ('set_max_length|set_range|set_size_request|max_length\s*\(')) {
                $problems += "$relative`:$($index + 1) 硬编码阈值 $($rule.Literal)（业务键 $($rule.Key)）：$trimmed"
            }
        }
    }
}

if ($problems.Count -gt 0) {
    Write-Host "业务阈值硬编码检查失败：$($problems.Count) 项"
    foreach ($problem in $problems) { Write-Host "  - $problem" }
    Write-Host "口径：$($rules[0].Why)"
    exit 1
}

Write-Host "业务阈值硬编码检查通过：$($rules.Count) 条规则，客户端无残留硬编码"
exit 0
