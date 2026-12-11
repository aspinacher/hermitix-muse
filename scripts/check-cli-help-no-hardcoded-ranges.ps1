param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-cli-help-no-hardcoded-ranges.ps1 - CLI help text must not freeze server-controlled ranges (2026-12-11)
#
# Purpose: several CLI arguments are bounded by muse_setting keys (history.query.limit.max,
#   materials.page.size.max, draw.count.min / draw.count.max, draw.tags.max.count ...). A 2026-12-11 audit found the
#   help text and code comments still quoting the old numbers: "--limit ... 服务端夹取 1..100", "materials.page.size.max
#   默认 200", "服务端另夹取 1..100". When an operator changes the setting, the documentation and the tool disagree:
#   the server accepts more (or less) than the help says. The help text now names the setting key and the behaviour
#   (the server clamps to the configured range) instead of a literal number.
#
#   This check keeps it that way: in the CLI sources, a comment or help text that mentions a setting key must not
#   also state a literal range or default for that key.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-cli-help-no-hardcoded-ranges.ps1
# Exit: 0 = no setting-bound range is frozen in the CLI text; 1 = N occurrences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# A setting key looks like word.word[.word] with an upper-case-free name; we look for the known shape used by
# muse_setting (for example material.name.max.length or draw.count.min).
$settingKeyPattern = '[a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*){1,}'
# A literal range or default next to it: "1..100", "1..1000", "默认 200", "最多 8 个".
$literalPattern = '(\d+\s*\.\.\s*\d+|默认\s*\d+|最多\s*\d+\s*个|上限\s*\d+)'

foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter '*.rs')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    $block = [System.Collections.Generic.List[string]]::new()
    $blockStart = 0
    for ($i = 0; $i -lt $lines.Length; $i++) {
        $line = $lines[$i]
        $isComment = $line -match '^\s*(///|//!|//)'
        if ($isComment) {
            if ($block.Count -eq 0) { $blockStart = $i + 1 }
            $block.Add($line)
            continue
        }
        if ($block.Count -gt 0) {
            $text = ($block -join [char]10)
            if ($text -match $settingKeyPattern -and $text -match $literalPattern) {
                $problems += ($file.Name + ':' + $blockStart + ' states a setting-bound range literally in a comment that also names the setting key; name the key and the behaviour instead')
            }
            $block.Clear()
        }
    }
    if ($block.Count -gt 0) {
        $text = ($block -join [char]10)
        if ($text -match $settingKeyPattern -and $text -match $literalPattern) {
            $problems += ($file.Name + ':' + $blockStart + ' states a setting-bound range literally in a comment that also names the setting key; name the key and the behaviour instead')
        }
    }
}

Write-Host 'CLI help range check: comments that name a setting key must not freeze its range'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' frozen setting range(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: say which setting decides the limit and that the server clamps to it, without repeating the number.'
    exit 1
}
Write-Host 'OK: the CLI text names the setting keys without freezing their ranges'
exit 0
