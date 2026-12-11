param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-decision-package.ps1 - every pending decision must be actionable (2026-12-09, extended 2026-12-11)
#
# Purpose: pending decisions used to live scattered across governance docs as one-line entries
#   ("P1-1 …", "P1-2/P1-3 …"), which forced the user to dig through several documents to answer.
#   They are now collected in docs/评审记录/待裁定事项-2026-12-09.md. This check keeps that file from
#   degrading back into a bare list: every decision must state the current facts, the impact, the
#   available options, a recommendation, and HOW TO ANSWER.
#
#   The package may span several volumes (the 2026-12-09 volume reached the 15 KB cap, so the 2026-12-11
#   additions live in a continuation file). EVERY volume is checked, so a new volume cannot bypass the
#   required sections.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-decision-package.ps1
# Exit: 0 = every decision section is complete; 1 = N incomplete sections listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$packagePaths = @(
    (Join-Path $root 'docs\评审记录\待裁定事项-2026-12-09.md'),
    (Join-Path $root 'docs\评审记录\待裁定事项-2026-12-11-续.md')
) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf }

if ($packagePaths.Count -eq 0) {
    Write-Host ('FAILED: no decision package found under ' + (Join-Path $root 'docs\评审记录'))
    exit 1
}

$text = ''
foreach ($packagePath in $packagePaths) {
    $text += [System.IO.File]::ReadAllText($packagePath) + "`n"
}

# 每条决策段（以二级标题「## N. Q-0909-N …」开头）必须具备五个部分。
$requiredParts = @('现状事实', '影响面', '可选方案与代价', '我的建议', '回答格式')
# 「影响面」在纯授权/配合类条目可能写作别的说法，故按语义宽松匹配：影响 / 需要你做。
$looseParts = @('影响面', '需要你做')

$lines = $text -split "`r?`n"
$sections = @()
$current = $null
foreach ($line in $lines) {
    if ($line -match '^## \d+\.\s+(Q-0909-\d+)') {
        if ($null -ne $current) { $sections += $current }
        $current = [pscustomobject]@{ Id = $matches[1]; Body = '' }
    } elseif ($null -ne $current) {
        $current.Body += $line + "`n"
    }
}
if ($null -ne $current) { $sections += $current }

$problems = @()
if ($sections.Count -eq 0) {
    $problems += '决策包里没有任何「## N. Q-0909-N」决策段'
}
$seen = @{}
foreach ($section in $sections) {
    if ($seen.ContainsKey($section.Id)) {
        $problems += ($section.Id + ' 在决策包中出现了多次（编号必须唯一）')
    }
    $seen[$section.Id] = $true
    $body = $section.Body
    foreach ($part in $requiredParts) {
        if ($part -eq '影响面') {
            $hit = $false
            foreach ($alternative in $looseParts) {
                if ($body.Contains($alternative)) { $hit = $true }
            }
            if (-not $hit) { $problems += ($section.Id + ' 缺少「影响面」或「需要你做」段') }
        } elseif (-not $body.Contains($part)) {
            $problems += ($section.Id + ' 缺少「' + $part + '」段')
        }
    }
}

Write-Host ('decision package check: ' + $sections.Count + ' decision(s) checked across ' + $packagePaths.Count + ' volume(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' incompleteness found')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: every pending decision is actionable (facts + impact + options + recommendation + how to answer)'
exit 0
