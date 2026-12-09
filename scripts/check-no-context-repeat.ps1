# check-no-context-repeat.ps1 - forbid repeating the app-wide context name inside pages (2026-12-09)
#
# Purpose: the app-wide context (engineering project / 创作工程) is shown ONCE, in the top bar
#   (top-bar pure text). Requirement CON-06 says "pages must not repeat the selected project
#   name at the top right", and prototype P-1 / W-02 say "the project name appears only in
#   the top bar; P1 page has no repeated project name" (W-02's verdict box was unchecked, i.e.
#   the audit found it violating).
#
#   Mature practice agrees (researched 2026-12-09):
#     - PatternFly "Context Selector": an app-wide context selector belongs in the masthead;
#       different contexts share navigation and differ only in the data shown.
#     - GNOME guidance: do not pile sub-list complexity into a GtkDropDown; use one level per
#       dropdown instead.
#
#   Audit P2-4 found the preference ownership dropdown rendered labels as "<project> / <purpose>",
#   which both repeated the context name and offered purposes of projects the user cannot even
#   reach (the project switcher was removed on 2026-12-06).
#
# Usage: pwsh -File scripts/check-no-context-repeat.ps1
# Exit: 0 = no context-name repetition in page-level UI code; 1 = N violations listed.
#
# Rules: for each listed file, the forbidden pattern must NOT appear. Patterns target the
#   "context name glued to another name with a separator" shape that used to render as
#   "<project> / <purpose>".

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$rules = @(
    [pscustomobject]@{
        File = 'apps/desktop/src/ui_prefs.rs'
        Forbidden = @(
            'format!("{} / {}"',
            'project_names',
            'project_ids'
        )
        Why = '偏好归属下拉曾用「工程名 / 目的名」作 label（违 CON-06 / 原型 W-02）；且工程名映射缓存已随该修复删除（死存储）。'
    },
    [pscustomobject]@{
        File = 'apps/desktop/src/ui_draw.rs'
        Forbidden = @('format!("{} / {}"')
        Why = '抽卡页（P1）不得把上下文名与另一名用分隔符拼接后重复展示。'
    },
    [pscustomobject]@{
        File = 'apps/desktop/src/ui_purpose.rs'
        Forbidden = @('format!("{} / {}"')
        Why = '抽卡目的管理面板位于 P1 抽卡页，不得把上下文名与另一名用分隔符拼接后重复展示。'
    }
)

$problems = @()
foreach ($rule in $rules) {
    $path = Join-Path $root ($rule.File -replace '/', '\')
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $problems += "规则目标文件不存在：$($rule.File)"
        continue
    }
    $text = [System.IO.File]::ReadAllText($path)
    $lines = [System.IO.File]::ReadAllLines($path)
    foreach ($pattern in $rule.Forbidden) {
        for ($i = 0; $i -lt $lines.Length; $i++) {
            if ($lines[$i].Contains($pattern)) {
                $problems += "$($rule.File):$($i + 1) 出现被禁模式 '$pattern' —— $($rule.Why)"
            }
        }
    }
}

if ($problems.Count -gt 0) {
    Write-Host ('context-name repetition check FAILED: ' + $problems.Count + ' violation(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}

Write-Host ('context-name repetition check OK: ' + $rules.Count + ' file rule(s), no context name repeated in page UI')
exit 0