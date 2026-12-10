# 文档族章节完整性机检（2026-12-09 立）

# check-doc-sections.ps1 — 文档族章节完整性机检（2026-12-09 立）
#
# 背景：规则22⑪ 分卷时出现**内容被覆盖**的真实事故——把 §8.7「独立审计 13 条偏差清单」
#       从母卷切到子卷时，边界取错（切了 §8.9 之前的全部内容），导致该清单整体丢失；
#       母卷指针却仍写着「详见子卷」，**悬空但看不出**——直到需要更新 Q 项状态时才暴露。
#       人读发现不了（文件仍「看起来完整」），故建机检：凡声明「详见某子卷」的指针，
#       必须能在子卷里找到对应章节标题。
#
# 用法：pwsh -File scripts/check-doc-sections.ps1
# 返回：exit 0 = 指针全部有效；exit 1 = 有指针指向不存在的章节（逐条列出）。
#
# 规则表：母文件 → 子文件 → 子文件里必须存在的章节标题（正则片段）。

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$rules = @(
    [pscustomobject]@{
        Parent = 'docs/方案文档/重构治理规划-2026-12-09.md'
        Child = 'docs/方案文档/重构治理规划-2026-12-09-审计偏差.md'
        MustContain = @('### 8\.7 独立审计的 13 条偏差', 'Q-0909-1 目的通道抽卡语义', 'P2-6 ')
    },
    [pscustomobject]@{
        Parent = 'docs/方案文档/重构治理规划-2026-12-09.md'
        Child = 'docs/方案文档/重构治理规划-2026-12-09-机器可读契约.md'
        MustContain = @('### 8\.9 第四批', '### 8\.10 第五批', '### 8\.11 第六批', '### 8\.12 第七批')
    },
    [pscustomobject]@{
        Parent = 'docs/交付成果/阶段总结-2026-12-09.md'
        Child = 'docs/交付成果/阶段总结-2026-12-09-第二批.md'
        MustContain = @('### 1\.2 第二批', '### 2\.2 第二批踩坑')
    },
    [pscustomobject]@{
        Parent = 'docs/交付成果/阶段总结-2026-12-09.md'
        Child = 'docs/交付成果/阶段总结-2026-12-09-第三批-分卷/阶段总结-2026-12-09-第三批-卷01.md'
        MustContain = @('### 1\.5 第四至第七批', '### 2\.5 第四至第七批踩坑', '### 1\.7 第四轮')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷01.md'
        MustContain = @('### 211\.1 起点', '### 211\.17 第四轮')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷01.md'
        MustContain = @('### 211\.18 第五批', '### 211\.21 第八批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷02-卷01-卷01.md'
        MustContain = @('### 211\.22 第九批', '### 211\.27 第十五批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷02-卷01-卷02-卷01.md'
        MustContain = @('### 211\.28 第十六批', '### 211\.34 第二十三批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷02-卷01-卷02-卷02-卷01-卷01.md'
        MustContain = @('### 211\.35 第二十四批', '### 211\.42 第三十一批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷02-卷01-卷02-卷02-卷01-卷02-卷01.md'
        MustContain = @('### 211\.47 第三十六批', '### 211\.54 第四十批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷02-卷01-卷02-卷02-卷02.md'
        MustContain = @('### 211\.43 第三十二批', '### 211\.46 第三十五批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = '开发交接-分卷/开发交接-卷02-卷02-卷02.md'
        MustContain = @('### 211\.29 第十七批')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = 'docs/数据资料/归档/交接记录-§211-第二轮补记-分卷/交接记录-§211-第二轮补记-卷01.md'
        MustContain = @('### 211\.12 第三批', '### 211\.13 第四批', '### 211\.14 第四至第七批', '### 211\.15 下一步第一动作')
    },
    [pscustomobject]@{
        Parent = 'docs/方案文档/数据库迁移序列定稿.md'
        Child = 'docs/方案文档/数据库迁移序列-实施明细卷.md'
        MustContain = @('### V12', '### V13', '### V14', '### V15')
    },
    [pscustomobject]@{
        Parent = '开发交接-索引.md'
        Child = 'docs/数据资料/归档/交接记录-§211-第二轮补记-分卷/交接记录-§211-第二轮补记-卷02.md'
        MustContain = @('### 211\.10 独立审计 13 条偏差', '### 211\.16 第三轮')
    },
    [pscustomobject]@{
        Parent = 'docs/方案文档/数据库迁移序列定稿.md'
        Child = 'docs/方案文档/数据库迁移序列-默认值登记卷.md'
        MustContain = @('DDL DEFAULT 全量登记')
    }
)

$problems = @()
foreach ($rule in $rules) {
    $childPath = Join-Path $root ($rule.Child -replace '/', '\')
    if (-not (Test-Path -LiteralPath $childPath -PathType Leaf)) {
        $problems += "子卷不存在：$($rule.Child)（母文件 $($rule.Parent) 的指针悬空）"
        continue
    }
    $childText = [System.IO.File]::ReadAllText($childPath)
    foreach ($pattern in $rule.MustContain) {
        if ($childText -notmatch $pattern) {
            $problems += "子卷缺章节：$($rule.Child) 未找到 /$pattern/（母文件 $($rule.Parent) 声明了指向它）"
        }
    }
}

if ($problems.Count -gt 0) {
    Write-Host "文档族章节完整性检查失败：$($problems.Count) 项"
    foreach ($problem in $problems) { Write-Host "  - $problem" }
    exit 1
}

Write-Host "文档族章节完整性检查通过：$($rules.Count) 组指针，子卷章节齐全"
exit 0
