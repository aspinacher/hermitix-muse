param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-copy-template-coverage.ps1 - every prototype copy template must exist in the implementation (2026-12-11)
#
# Purpose: docs/原型设计/原型设计-交互规范-2026-12-07.md section 7.2 defines 16 copy templates (3 empty states,
#   5 error states, 8 operation feedbacks). They are the user's contract for what every state says, and a
#   2026-12-11 audit found the layer had never been checked: the requirement tables, the prototype walkthrough
#   table and the traceability matrix all existed, but nothing connected the copy templates to the code.
#   The audit itself showed all 16 templates are implemented (14 verbatim, 2 with equivalent wording: the
#   "save defaults" feedback reads "已保存：默认轮数 … " and the pool-too-small error lives in the server
#   as "… 个候选词条，无法无重复抽取 … 轮"), so this check locks that in rather than reporting a defect.
#
#   Each template contributes one or more key phrases that must appear SOMEWHERE in the implementation. The
#   search covers the desktop client, the Rust core/client/CLI and the Java server, because some copy is
#   produced server-side (pool too small, tag intersection, strict preference) and shown by the client.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-copy-template-coverage.ps1
# Exit: 0 = every copy template is represented in the implementation; 1 = N missing templates listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Get-ImplementationText {
    $paths = @(
        'apps\desktop\src',
        'crates\muse-core\src',
        'crates\muse-client\src',
        'crates\muse-cli\src',
        'server\src\main\java'
    )
    $parts = @()
    foreach ($relative in $paths) {
        $dir = Join-Path $root $relative
        if (-not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
        foreach ($file in (Get-ChildItem $dir -Recurse -File -Include '*.rs', '*.java')) {
            $parts += [System.IO.File]::ReadAllText($file.FullName)
        }
    }
    return ($parts -join "`n")
}

$implementation = Get-ImplementationText

# Key phrases per template. Where the implementation uses different wording, the phrase below is the part
# both sides share; a template is considered implemented when at least one of its phrases is present.
$templates = @(
    @{ Id = 'empty-no-project'; Phrases = @('尚未选择工程') },
    @{ Id = 'empty-no-purpose'; Phrases = @('暂无抽卡目的') },
    @{ Id = 'empty-no-result'; Phrases = @('还没有抽卡结果') },
    @{ Id = 'error-not-connected'; Phrases = @('未连接：') },
    @{ Id = 'error-pool-too-small'; Phrases = @('无法无重复抽取', '候选不足') },
    @{ Id = 'error-tag-no-intersection'; Phrases = @('没有交集') },
    @{ Id = 'error-strict-preference-empty'; Phrases = @('白名单偏好命中', '命中 0 条') },
    @{ Id = 'error-save-defaults-failed'; Phrases = @('保存失败：') },
    @{ Id = 'feedback-project-created'; Phrases = @('已创建并设为当前工程') },
    @{ Id = 'feedback-purpose-disabled-or-deleted'; Phrases = @('已停用', '已删除') },
    @{ Id = 'feedback-draw-done'; Phrases = @('抽卡完成：') },
    @{ Id = 'feedback-favorite-toggled'; Phrases = @('已收藏', '已取消收藏') },
    @{ Id = 'feedback-copied'; Phrases = @('已复制') },
    @{ Id = 'feedback-exported'; Phrases = @('已写入') },
    @{ Id = 'feedback-defaults-saved'; Phrases = @('已保存默认值', '已保存：默认轮数') },
    @{ Id = 'feedback-theme-switched'; Phrases = @('已切换') }
)

$missing = @()
foreach ($template in $templates) {
    $hit = $false
    foreach ($phrase in $template.Phrases) {
        if ($implementation.Contains($phrase)) { $hit = $true; break }
    }
    if (-not $hit) { $missing += $template }
}

Write-Host ('copy template coverage check: ' + $templates.Count + ' template(s) from the prototype checked against the implementation')
if ($missing.Count -gt 0) {
    Write-Host ('FAILED: ' + $missing.Count + ' copy template(s) have no implementation wording')
    foreach ($template in $missing) { Write-Host ('  - ' + $template.Id + ' (expected one of: ' + ($template.Phrases -join ' / ') + ')') }
    Write-Host 'Fix: implement the template wording (client or server side), or update the prototype template deliberately.'
    exit 1
}
Write-Host 'OK: every prototype copy template is represented in the implementation'
exit 0
