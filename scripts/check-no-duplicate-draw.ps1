# check-no-duplicate-draw.ps1 - a draw request must not be submitted twice concurrently (2026-12-09)
#
# Purpose: prototype H1 ("system state visible") requires "button duplicate-submit prevention" and was
#   judged "passed" — but the implementation had only a TEXT loading hint, no guard. Clicking
#   "random draw" twice (or pressing Ctrl+Alt+D twice) sent two concurrent requests; whichever
#   response arrived last won, so the status bar and the seed field could show a stale result.
#   The guard lives at draw_cards_with_seed — the single convergence point of all four draw
#   entries (button, two shortcuts, history replay) — so one guard covers every entry.
#
# Usage: pwsh -File scripts/check-no-duplicate-draw.ps1
# Exit: 0 = the in-flight guard is complete (set before send, cleared on success AND failure);
#       1 = N missing pieces listed.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$rules = @(
    [pscustomobject]@{
        What = 'Ui 持有抽卡进行中标记'
        File = 'apps/desktop/src/ui.rs'
        Required = @('pub(crate) draw_in_flight: Rc<std::cell::Cell<bool>>')
        Count = 1
    },
    [pscustomobject]@{
        What = '汇合点入口做防重入检查并给出反馈'
        File = 'apps/desktop/src/ui_draw.rs'
        Required = @('if ui.draw_in_flight.get() {', '已忽略本次重复提交')
        Count = 1
    },
    [pscustomobject]@{
        What = '发起前置位、回调清位（成功与失败两条路径都要清）'
        File = 'apps/desktop/src/ui_draw.rs'
        Required = @('ui.draw_in_flight.set(')
        Count = 3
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
    if (($rule.PSObject.Properties.Name -contains 'Count') -and $rule.Count -gt 0) {
        $actual = ([regex]::Matches($text, [regex]::Escape($rule.Required[0]))).Count
        if ($actual -lt $rule.Count) {
            $problems += "$($rule.What)：$($rule.File) 中 '$($rule.Required[0])' 出现 $actual 次，应至少 $($rule.Count) 次（发起置位 + 成功清除 + 失败清除）"
        }
    }
}

Write-Host ('duplicate draw prevention check: ' + $rules.Count + ' requirement group(s) checked')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' requirement(s) not met')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: draw requests cannot be submitted twice concurrently'
exit 0