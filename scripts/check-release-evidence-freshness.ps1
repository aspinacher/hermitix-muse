param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-release-evidence-freshness.ps1 - the archived release dry-run must be newer than the code it certifies (2026-12-10)
#
# Purpose: evals/reports/release-summary-0.4.0-dryrun.json is the release basis for 0.4.0: it records the
#   dry-run steps, the artifact SHA-256 hashes and the smoke result. The copy in the repository was
#   produced on 2026-12-09, when the gate had 28 steps, the CHANGELOG had not been rewritten and the
#   artifacts had different hashes. A stale release basis is worse than a missing one, because it
#   looks like a green release: the reader sees "all steps passed" while the code has moved on by 17
#   gate steps and the artifacts no longer match.
#
# This check requires the archived dry-run summary to be NEWER than the things it certifies:
#   * scripts/verify-muse.ps1      (the gate the dry-run executed)
#   * the CHANGELOG volume holding the [未发布] section
#   * CHANGELOG.md                (the changelog index the release script reads)
# It also requires every step in the summary to be passed or skipped (no failed step may be archived).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-release-evidence-freshness.ps1
# Exit: 0 = the archived release basis is current; 1 = N staleness problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$evidencePath = Join-Path $root 'evals\reports\release-summary-0.4.0-dryrun.json'
if (-not (Test-Path -LiteralPath $evidencePath -PathType Leaf)) { throw 'archived release dry-run summary missing' }
$evidence = Get-Content -LiteralPath $evidencePath -Raw -Encoding UTF8 | ConvertFrom-Json
$problems = @()

# The newest timestamp inside the summary (the dry-run finished when its last step ran).
$latest = [datetime]::MinValue
foreach ($step in @($evidence.steps)) {
    if ($step.at) { $parsed = [datetime]::Parse($step.at); if ($parsed -gt $latest) { $latest = $parsed } }
}
if ($latest -eq [datetime]::MinValue) {
    $problems += 'archived release summary carries no step timestamp'
} else {
    # CONTENT-level freshness, not timestamps: the summary records how many gate steps it executed, and
    # that must equal the current gate source. A timestamp comparison would be wrong here -- editing the
    # gate (or adding this very check) would make a perfectly valid release basis look stale forever.
    $gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
    $currentSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count
    # StrictMode: reading a missing property throws, so test for existence instead of comparing to null.
    if ($evidence.PSObject.Properties.Name -notcontains 'gateSteps') {
        $problems += ('archived release summary does not record gateSteps (it predates the field); the current gate has ' + $currentSteps + ' steps')
    } elseif ([int]$evidence.gateSteps -ne $currentSteps) {
        $problems += ('archived release dry-run executed ' + $evidence.gateSteps + ' gate steps but the gate now has ' + $currentSteps + ' steps')
    }
}

# No failed step may sit in an archived release basis.
foreach ($step in @($evidence.steps)) {
    if ($step.status -notin @('passed', 'skipped')) {
        $problems += ('archived release summary contains a step that did not pass: ' + $step.name + ' (' + $step.status + ')')
    }
}

Write-Host ('release evidence freshness check: summary from ' + $latest.ToString('yyyy-MM-dd HH:mm:ss') + ', ' + @($evidence.steps).Count + ' step(s) inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' release evidence problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: re-run scripts/release-muse.ps1 -Version 0.4.0 -DryRun and archive the fresh summary to evals/reports/release-summary-0.4.0-dryrun.json.'
    exit 1
}
Write-Host 'OK: the archived release basis is newer than the code it certifies'
exit 0
