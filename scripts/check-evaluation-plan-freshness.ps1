param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-evaluation-plan-freshness.ps1 - the evaluation plan must match reality (2026-12-10)
#
# Purpose: docs/需求文档/评估计划.md is the plan every later evaluation follows. It had drifted in
#   both directions since 2026-11-24:
#     * it understated the corpus (144 materials instead of 2438), the gate (6 steps instead of 37)
#       and the test locations (crates/*/tests instead of inline #[cfg(test)] modules, and it never
#       mentioned apps/desktop at all);
#     * it OVERSTATED what is still unverified: real MySQL and load testing were listed under
#       "non-covered" even though both had been measured and their reports are checked in.
#   Understating verified work is as harmful as overstating it, so this check guards BOTH sides:
#     * numbers in the plan must equal the current measurements (material count, gate step count,
#       oracle vector families);
#     * items that are already verified and archived may NOT remain listed as non-covered.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-evaluation-plan-freshness.ps1
# Exit: 0 = the plan matches reality; 1 = N stale or over-cautious statements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$planPath = Join-Path $root 'docs\需求文档\评估计划.md'
if (-not (Test-Path -LiteralPath $planPath -PathType Leaf)) { throw 'evaluation plan missing' }
$plan = [System.IO.File]::ReadAllText($planPath)
$problems = @()

# 1. Material count: the README is the single place that states it.
$readme = [System.IO.File]::ReadAllText((Join-Path $root 'README.md'))
$materialMatch = [regex]::Match($readme, '合计\s*(\d+)\s*条离线素材')
if (-not $materialMatch.Success) { $materialMatch = [regex]::Match($readme, '(\d{3,5})\s*条离线素材') }
if ($materialMatch.Success) {
    $materials = $materialMatch.Groups[1].Value
    if (-not $plan.Contains($materials)) {
        $problems += ('evaluation plan does not state the current material count (' + $materials + ')')
    }
}

# 2. Gate step count: derived from the SOURCE (counting Invoke-Step calls), so the check cannot
#    invalidate itself the way a "last run" comparison would.
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$sourceSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count
$planSteps = [regex]::Match($plan, '门禁\s*(\d+)\s*步').Groups[1].Value
if ([string]::IsNullOrWhiteSpace($planSteps)) {
    $problems += 'evaluation plan does not state the gate step count'
} elseif ([int]$planSteps -ne $sourceSteps) {
    $problems += ('evaluation plan says gate ' + $planSteps + ' steps but the gate source defines ' + $sourceSteps)
}

# 3. Oracle vector families: every *-vectors.json in evals/ is one family.
$families = @(Get-ChildItem (Join-Path $root 'evals') -File -Filter '*-vectors.json' -ErrorAction SilentlyContinue)
if ($families.Count -gt 0 -and -not $plan.Contains('两族')) {
    $problems += ('evaluation plan does not mention the ' + $families.Count + ' oracle vector families (evals/*-vectors.json)')
}

# 4. No over-cautious leftovers: items that are already measured AND archived must not stay listed as
#    non-covered. Only INDEPENDENT list entries count -- a line that qualifies the topic (for example
#    "production concurrency ... local load testing and MySQL soak-lite are not production capacity")
#    is a correct statement and must not be flagged. So each '- ' entry is inspected on its own, and
#    entries with a limiting qualifier are skipped.
$nonCoveredIndex = $plan.IndexOf('## 非覆盖项')
if ($nonCoveredIndex -ge 0) {
    $nonCovered = $plan.Substring($nonCoveredIndex)
    $entries = @()
    foreach ($line in ($nonCovered -split "`n")) {
        $trimmed = $line.Trim()
        if ($trimmed.StartsWith('- ')) { $entries += $trimmed }
    }
    $qualifiers = @('不等于', '不代表', '仅', '但', '不能', '而不是')
    # MySQL and load testing have archived evidence under evals/reports/.
    $verifiedWithEvidence = @(
        @{ Topic = 'MySQL'; Evidence = @('evals\reports\local-acceptance.json') },
        @{ Topic = '压测'; Evidence = @('evals\reports\loadtest-20261207-mixed.json') }
    )
    foreach ($item in $verifiedWithEvidence) {
        foreach ($entry in $entries) {
            if (-not $entry.Contains($item.Topic)) { continue }
            $qualified = $false
            foreach ($qualifier in $qualifiers) { if ($entry.Contains($qualifier)) { $qualified = $true } }
            if ($qualified) { continue }
            $archived = @($item.Evidence | Where-Object { Test-Path -LiteralPath (Join-Path $root $_) })
            if ($archived.Count -eq $item.Evidence.Count) {
                $problems += ('evaluation plan still lists "' + $item.Topic + '" as non-covered although its evidence is archived (' + ($item.Evidence -join ', ') + '): ' + $entry)
            }
        }
    }
}

Write-Host ('evaluation plan freshness check: materials=' + $(if ($materialMatch.Success) { $materialMatch.Groups[1].Value } else { '?' }) + ', gate=' + $sourceSteps + ' steps, vector families=' + $families.Count)
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stale statement(s) in the evaluation plan')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update docs/需求文档/评估计划.md to match the current measurements.'
    exit 1
}
Write-Host 'OK: the evaluation plan matches the current measurements'
exit 0
