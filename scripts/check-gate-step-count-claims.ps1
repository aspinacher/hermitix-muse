param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-gate-step-count-claims.ps1 - current documents must state the CURRENT gate step count (2026-12-10)
#
# Purpose: several documents state how many steps the gate has. The existing runbook check compares the
#   STEP LIST and the step names, but not a prose sentence such as "verify-muse.ps1 (45 steps)" or
#   "gate entry run-gate (28 steps)" -- those drifted to 45 and 28 while the gate had already grown to 48.
#   A 2026-12-11 audit found exactly those two stale sentences (the runbook and the stage-gate review),
#   and every added gate step would otherwise require hunting them down by hand.
#
#   Scope: CURRENT documents only (the runbook, the stage-gate review, README, the evaluation plan and
#   the decision package). Historical batch records intentionally keep the step numbers they had at the
#   time ("gate step 17" etc.) -- rewriting history would be wrong, so those are excluded.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-gate-step-count-claims.ps1
# Exit: 0 = every current document states the current step count; 1 = N stale statements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$sourceSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count

$documents = @(
    'docs\评审记录\阶段门评审.md',
    'docs\需求文档\评估计划.md',
    'docs\评审记录\待裁定事项-2026-12-09.md',
    'docs\评审记录\风险登记册.md',
    'README.md'
)

# The release runbook is split into volumes when it grows past the document size cap, so the family
# (发布运行手册-*.md, excluding the index) is checked as well.
$runbookVolumes = @(Get-ChildItem (Join-Path $root 'docs\交付成果') -Recurse -File -Filter '发布运行手册-*.md' | Where-Object { $_.Name -notlike '*索引*' } | Sort-Object FullName | ForEach-Object { $_.FullName.Substring($root.Length + 1) })
$documents = @($documents) + $runbookVolumes

$problems = @()
$checked = 0
foreach ($relative in $documents) {
    $path = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $problems += ('document missing: ' + $relative); continue }
    $text = [System.IO.File]::ReadAllText($path)
    $claims = 0
    # Forms: "N 步门禁本体", "门禁 N 步", "门禁（ N 步）", "（ N 步门禁", "门禁现为 N 步".
    foreach ($pattern in @('(\d+)\s*步门禁', '门禁(?:现为|共|本体|共|入口)?\s*[（(]?\s*(\d+)\s*步')) {
        foreach ($match in [regex]::Matches($text, $pattern)) {
            $value = 0
            foreach ($group in $match.Groups) { if ($group.Value -match '^(\d+)$') { $value = [int]$Matches[1]; break } }
            if ($value -le 0) { continue }
            # A sentence that explicitly contrasts with the past ("原稿停留在 2026-11-24 (144 materials,
            # 6 gate steps)") describes HISTORY, not the current gate. Such sentences are correct as they
            # stand, so they are not claims about the present and must not fail the check.
            $start = [Math]::Max(0, $match.Index - 80)
            $context = $text.Substring($start, [Math]::Min(160, $text.Length - $start))
            if ($context -match '原稿|历史|当时|此前|停留在|曾是|早于|快照') { continue }
            $claims++
            if ($value -ne $sourceSteps) {
                $problems += ($relative + ' states "' + $match.Value.Trim() + '" but the gate source defines ' + $sourceSteps + ' steps')
            }
        }
    }
    $checked += $claims
}

Write-Host ('gate step count claims check: ' + $documents.Count + ' current document(s), ' + $checked + ' claim(s) compared against ' + $sourceSteps + ' source steps')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stale step-count claim(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update the statement to the current step count (historical batch records are excluded on purpose).'
    exit 1
}
Write-Host 'OK: every current document states the current gate step count'
exit 0
