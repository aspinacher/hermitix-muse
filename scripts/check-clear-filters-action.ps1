param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-clear-filters-action.ps1 - the library filter panel must offer a working "clear all" action (2026-12-11)
#
# Purpose: the shared industry-practice research (素材系统-抽卡管理, entry 7 and anti-pattern 5) requires a
#   visible, one-click way to clear all filters, and warns that filter state becomes a black box when the
#   user can only undo it field by field. A 2026-12-11 audit of apps/desktop/src/library_build.rs showed
#   the library page had category / status / sort / keyword / page-size filters, a result count
#   ("total" is the count under the CURRENT filter, verified in MuseMaterialPage) and paging -- but NO way to
#   clear them all at once. This check keeps the action present and complete:
#     * a "清除全部筛选" button must exist in the library page;
#     * it must reset every filter control: category, status, sort, page size and the keyword entry;
#     * it must return to the first page and reload the list.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-clear-filters-action.ps1
# Exit: 0 = the clear-all action exists and resets every filter; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$sourcePath = Join-Path $root 'apps\desktop\src\library_build.rs'
if (-not (Test-Path -LiteralPath $sourcePath -PathType Leaf)) { throw 'library_build.rs missing' }
$source = [System.IO.File]::ReadAllText($sourcePath)

$problems = @()

if ($source -notmatch '清除全部筛选') {
    $problems += 'the library filter panel has no 「清除全部筛选」 button'
}

# Isolate the callback body of the clear-all button and check that it resets each filter control.
$callback = ''
$match = [regex]::Match($source, 'clear_filters_button\.connect_clicked\(\{(?s)(.*?)\n    \}\);')
if (-not $match.Success) {
    $problems += 'the 「清除全部筛选」 button has no click handler'
} else {
    $callback = $match.Groups[1].Value
    $required = @(
        @{ Pattern = 'category\.set_selected\(0\)'; Meaning = '分类（首项 = 全部分类）' },
        @{ Pattern = 'status_filter\.set_selected\(0\)'; Meaning = '状态（首项 = 全部状态）' },
        @{ Pattern = 'sort\.set_selected\(0\)'; Meaning = '排序（首项 = 最新优先）' },
        @{ Pattern = 'size\.set_selected\(0\)'; Meaning = '每页条数（首项 = 默认）' },
        @{ Pattern = 'search\.set_text\(""\)'; Meaning = '关键词（清空）' },
        @{ Pattern = 'page\.set\(1\)'; Meaning = '回到第 1 页' },
        @{ Pattern = 'load\(&library\)'; Meaning = '立即重新检索' }
    )
    foreach ($item in $required) {
        if ($callback -notmatch $item.Pattern) {
            $problems += ('the 「清除全部筛选」 handler does not reset ' + $item.Meaning + ' (expected ' + $item.Pattern + ')')
        }
    }
}

Write-Host ('clear-filters action check: library filter panel inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: provide a 「清除全部筛选」 button that resets every filter control, returns to page 1 and reloads.'
    exit 1
}
Write-Host 'OK: the library panel offers a complete clear-all-filters action'
exit 0
