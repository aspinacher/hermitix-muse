# check-decision-package.ps1 - every pending decision must be actionable (2026-12-09)
#
# Purpose: pending decisions used to live scattered across governance docs as one-line entries
#   ("P1-1 …", "P1-2/P1-3 …"), which forced the user to dig through several documents to answer.
#   They are now collected in docs/评审记录/待裁定事项-2026-12-09.md. This check keeps that file from
#   degrading back into a bare list: every decision must state the current facts, the impact, the
#   available options, a recommendation, and HOW TO ANSWER.
#
# Usage: pwsh -File scripts/check-decision-package.ps1
# Exit: 0 = every decision section is complete; 1 = N incomplete sections listed.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$packagePath = Join-Path $root 'docs\评审记录\待裁定事项-2026-12-09.md'

if (-not (Test-Path -LiteralPath $packagePath -PathType Leaf)) {
    Write-Host ('FAILED: 决策包不存在 ' + $packagePath)
    exit 1
}

$text = [System.IO.File]::ReadAllText($packagePath)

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
foreach ($section in $sections) {
    $body = $section.Body
    foreach ($part in $requiredParts) {
        if ($part -eq '影响面') {
            $hit = $false
            foreach ($alternative in $looseParts) {
                if ($body.Contains($alternative)) { $hit = $true }
            }
            if (-not $hit) { $problems += "$($section.Id) 缺少「影响面」或「需要你做」段" }
        } elseif (-not $body.Contains($part)) {
            $problems += "$($section.Id) 缺少「$part」段"
        }
    }
}

Write-Host ('decision package check: ' + $sections.Count + ' decision(s) checked')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' incompleteness found')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: every pending decision is actionable (facts + impact + options + recommendation + how to answer)'
exit 0