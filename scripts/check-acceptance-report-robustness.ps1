param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-acceptance-report-robustness.ps1 - the acceptance report builder must survive a failed gate run (2026-12-11)
#
# Purpose: verify-muse.ps1 refreshes the local acceptance report BEFORE the first gate step, and that refresh
#   reads the PREVIOUS run's verify-summary.json. When the previous run failed early its summary has an empty
#   "steps" array, and the builder used @(...)[0] to pick the rust-tests / desktop-test steps -- which throws
#   "Index was outside the bounds of the array". The consequence is nasty: **one failed gate makes the next
#   gate fail in its preflight**, so a single failure cascades into two and the real cause gets buried.
#
#   The builder now selects with Select-Object -First 1, which yields $null on an empty collection instead of
#   throwing. This check keeps it that way: the builder may not index into a pipeline result directly.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-acceptance-report-robustness.ps1
# Exit: 0 = the builder cannot crash on an empty step list; 1 = N unsafe index sites listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$builder = Join-Path $root 'scripts\build-local-acceptance-report.ps1'
if (-not (Test-Path -LiteralPath $builder -PathType Leaf)) {
    $problems += 'the acceptance report builder was not found'
} else {
    $lines = [System.IO.File]::ReadAllLines($builder)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -match '@\([^)]*\)\s*\[\s*0\s*\]') {
            $problems += ('build-local-acceptance-report.ps1:' + ($i + 1) + ' indexes a pipeline result directly (@(...)[0]); an empty collection would throw and break the next gate run in its preflight')
        }
    }
}

Write-Host 'acceptance report robustness check: builder inspected for unguarded pipeline indexing'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' robustness problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: select with Select-Object -First 1 (or guard the index) so an empty step list yields $null.'
    exit 1
}
Write-Host 'OK: the acceptance report builder cannot crash on an empty step list'
exit 0
