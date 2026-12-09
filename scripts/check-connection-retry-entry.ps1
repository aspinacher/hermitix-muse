# check-connection-retry-entry.ps1 - connection failure must offer a clickable retry entry (2026-12-09)
#
# Purpose: requirement FUNC-07 acceptance says "Given 失败，Then 可读错误 + 重试入口" and prototype
#   H9 says "连接失败给重试入口" (both were judged satisfied, but the implementation only had a
#   *text* hint — "请检查服务地址与令牌后重试" — while the actual connect button lived in the
#   settings page, so a failed startup left the user without a clickable retry where the error
#   was shown). This check makes the requirement executable so the entry cannot silently vanish.
#
# Usage: pwsh -File scripts/check-connection-retry-entry.ps1
# Exit: 0 = the retry entry is wired (exists, hidden by default, shown on failure, hidden on success,
#        and clickable); 1 = N missing pieces listed.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$rules = @(
    [pscustomobject]@{
        What = 'Ui 持有重试入口控件'
        File = 'apps/desktop/src/ui.rs'
        Required = @('pub(crate) conn_retry_btn: gtk::Button')
    },
    [pscustomobject]@{
        What = '状态栏装配重试入口按钮（默认隐藏）'
        File = 'apps/desktop/src/ui_shell.rs'
        Required = @('conn_retry_btn.set_visible(false)', 'statusbar.append(&conn_retry_btn)')
    },
    [pscustomobject]@{
        What = '连接失败时显示重试入口、连接成功时隐藏'
        File = 'apps/desktop/src/ui_shell.rs'
        Required = @('ui.conn_retry_btn.set_visible(true)', 'ui.conn_retry_btn.set_visible(false)')
    },
    [pscustomobject]@{
        What = '重试入口可点击并重跑连接流程'
        File = 'apps/desktop/src/ui_build.rs'
        Required = @('conn_retry_btn.connect_clicked(', 'crate::ui_shell::connect_service(&ui)')
    }
)

$problems = @()
foreach ($rule in $rules) {
    $path = Join-Path $root ($rule.File -replace '/', '\')
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $problems += "$($rule.What)：目标文件不存在 $($rule.File)"
        continue
    }
    $text = [System.IO.File]::ReadAllText($path)
    $missing = @()
    foreach ($pattern in $rule.Required) {
        if (-not $text.Contains($pattern)) { $missing += $pattern }
    }
    if ($missing.Count -gt 0) {
        $problems += "$($rule.What)：$($rule.File) 缺少 $($missing -join ' / ')"
    }
}

Write-Host ('connection retry entry check: ' + $rules.Count + ' requirement group(s) checked')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' requirement(s) not met')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: connection failure offers a clickable retry entry'
exit 0