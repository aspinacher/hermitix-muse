# check-prototype-wiring.ps1 - assert prototype walkthrough requirements are wired in code (2026-12-09)
#
# Purpose: the prototype walkthrough table (原型设计-2026-12-05 §W-01..W-12) had **every** verdict
#   box unchecked, and H4 ("mutually-exclusive channels clear immediately and tell the user") was
#   marked "passed" while the implementation only cleared on ONE side (picking a category cleared the
#   purpose; picking a purpose did NOT clear the category checkboxes).
#   This script turns the walkthrough requirements into executable assertions so a judged item
#   cannot silently regress.
#
# Usage: pwsh -File scripts/check-prototype-wiring.ps1
# Exit: 0 = all asserted requirements are wired; 1 = N missing requirements listed.
#
# Rules: for each entry, the file must contain ALL required patterns.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$rules = @(
    [pscustomobject]@{
        Id = 'W-01'
        What = 'P1 顶栏只有品牌 + 当前工程名（纯文本）+ 设置；页签仅两项'
        File = 'apps/desktop/src/ui_shell.rs'
        Required = @('topbar.append(&project_label)', 'topbar.append(&settings_btn)', 'let tab_draw = page_tab_item', 'let tab_manage = page_tab_item')
        Note = '服务连接控件虽在此创建，但父容器挂载在设置页（顶栏不再承载）。'
    },
    [pscustomobject]@{
        Id = 'W-04a'
        What = 'P1 互斥：勾选分类 ⇒ 清除目的选择并反馈'
        File = 'apps/desktop/src/ui_shell.rs'
        Required = @('active_purpose_id.borrow_mut() = None', '已切换到按分类抽卡')
        Note = '分类侧清除。'
    },
    [pscustomobject]@{
        Id = 'W-04b'
        What = 'P1 互斥：选中目的 ⇒ 清除分类勾选并反馈（对称侧）'
        File = 'apps/desktop/src/ui_purpose.rs'
        Required = @('clear_category_selection(&ui)', '已取消分类选择')
        Note = '目的侧清除（2026-12-09 补齐；此前缺失，用户会看到「目的已选 + 分类也勾着」）。'
    },
    [pscustomobject]@{
        Id = 'W-05'
        What = '空态均有下一步引导'
        File = 'apps/desktop/src/ui_prefs.rs'
        Required = @('暂无偏好', '＋ 偏好')
        Note = '偏好空态；历史/输出/无工程空态另见同文件。'
    },
    [pscustomobject]@{
        Id = 'W-06'
        What = '失败均有可读落点'
        File = 'apps/desktop/src/ui_draw.rs'
        Required = @('append_log(ui, LogLevel::Error', 'ui.status.set_text')
        Note = '抽卡失败同时落状态栏与日志区。'
    },
    [pscustomobject]@{
        Id = 'W-07'
        What = 'P2 三段分区：检索卡 / 结果卡（新建·导入·导出·分页同卡）/ 编辑卡默认收起'
        File = 'apps/desktop/src/library_build.rs'
        Required = @('let filter_card', 'let result_card', 'form_revealer')
        Note = '三段分区。'
    },
    [pscustomobject]@{
        Id = 'W-08'
        What = 'P3 四卡功能均可操作（连接/保存默认值/查看只读配置/新建工程）'
        File = 'apps/desktop/src/ui_settings.rs'
        Required = @('let conn_card', 'let defaults_card', 'let server_card', 'let create_card')
        Note = '四卡齐备。'
    },
    [pscustomobject]@{
        Id = 'W-10'
        What = 'P1「管理目的」面板：新建/编辑/停用/删除（两步确认）与空态引导均可用'
        File = 'apps/desktop/src/ui_purpose.rs'
        Required = @('"编辑"', '"停用"', 'purpose_delete_armed', 'purpose_save_btn')
        Note = 'CRUD + 两步确认 + 表单模式。'
    },
    [pscustomobject]@{
        Id = 'W-12'
        What = '状态栏连接摘要常驻（FUNC-07）'
        File = 'apps/desktop/src/ui.rs'
        Required = @('conn_status_label', 'bar_status')
        Note = '连接摘要 + 通用状态栏。'
    }
)

$problems = @()
foreach ($rule in $rules) {
    $path = Join-Path $root ($rule.File -replace '/', '\')
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $problems += "$($rule.Id): 目标文件不存在 $($rule.File)"
        continue
    }
    $text = [System.IO.File]::ReadAllText($path)
    $missing = @()
    foreach ($pattern in $rule.Required) {
        if (-not $text.Contains($pattern)) { $missing += $pattern }
    }
    if ($missing.Count -gt 0) {
        $problems += "$($rule.Id) 未满足（$($rule.What)）：$($rule.File) 缺少 $($missing -join ' / ')。说明：$($rule.Note)"
    }
}

Write-Host ('prototype wiring check: ' + $rules.Count + ' requirement(s) checked')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' requirement(s) not wired')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: all asserted prototype walkthrough requirements are wired'
exit 0