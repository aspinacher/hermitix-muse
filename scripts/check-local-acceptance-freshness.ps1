param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-local-acceptance-freshness.ps1 - the acceptance report must match the current measurements (2026-12-10)
#
# Purpose: evals/reports/local-acceptance.json is the single "what was actually measured" summary that
#   README points readers to. It was generated on 2026-12-07 and every number in it had gone stale
#   (118 java tests, 18 contract paths, a gate of "six steps"), so readers were being misled while
#   the repository had moved to 36 gate steps, 31 endpoint operations and 157 java tests.
#
#   Regenerating it by hand does not work (the next change makes it stale again), so the report is
#   produced by scripts/build-local-acceptance-report.ps1 and this check compares the committed report
#   against the CURRENT measurements. If the numbers disagree, the report has to be refreshed by the
#   script -- it may not be edited by hand.
#
# Compared keys: gate.steps, javaTests.run, contract.openApiOperations, oracle.groups.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-local-acceptance-freshness.ps1
# Exit: 0 = the report matches the current measurements; 1 = N stale keys listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$reportPath = Join-Path $root 'evals\reports\local-acceptance.json'
$summaryPath = Join-Path $root 'artifacts\execution-logs\verify-summary.json'
if (-not (Test-Path -LiteralPath $reportPath -PathType Leaf)) { throw 'acceptance report missing' }
$report = ([System.IO.File]::ReadAllText($reportPath) | ConvertFrom-Json)

$problems = @()

# gate step count: derived from the SOURCE (counting Invoke-Step calls), not from the last run's
# summary. The gate contains this very check, so a report generated before the gate run would lag by
# one step and the check would fail against its own generator (self-reference). The STATUS still comes
# from the last run, because that is a genuine observation.
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$sourceSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count
if ([int]$report.gate.steps -ne $sourceSteps) {
    $problems += ('report says gate.steps=' + $report.gate.steps + ' but the gate source defines ' + $sourceSteps + ' steps')
}
if (Test-Path -LiteralPath $summaryPath -PathType Leaf) {
    $summary = ([System.IO.File]::ReadAllText($summaryPath) | ConvertFrom-Json)
    # The report's status is the OUTCOME OF THE PREVIOUS RUN, so it legitimately differs from the
    # summary of a run that is in progress or that failed earlier. Comparing it would fail the check for
    # the wrong reason and deadlock the refresh (the report is only rewritten after a successful run).
    if ($report.gate.status -ne $summary.status) {
        Write-Host ('NOTE: the report records gate.status=' + $report.gate.status + ' (outcome of the previous run) while the last summary says ' + $summary.status)
    }
}

# java test count (from the surefire reports of the last run)
$javaTotal = 0
$surefireDir = Join-Path $root 'server\target\surefire-reports'
if (Test-Path -LiteralPath $surefireDir) {
    foreach ($file in (Get-ChildItem -LiteralPath $surefireDir -Filter '*.txt')) {
        $match = Select-String -Path $file.FullName -Pattern 'Tests run: (\d+), Failures: (\d+), Errors: (\d+)' | Select-Object -Last 1
        if ($match) { $javaTotal += [int]$match.Matches[0].Groups[1].Value }
    }
    if ($javaTotal -gt 0 -and [int]$report.javaTests.run -ne $javaTotal) {
        $problems += ('report says javaTests.run=' + $report.javaTests.run + ' but the last run executed ' + $javaTotal + ' java tests')
    }
}

# contract operation count (straight from the contract file)
$contractText = [System.IO.File]::ReadAllText((Join-Path $root 'contracts\muse-openapi.yaml'))
$operations = 0
$inPaths = $false
foreach ($line in ($contractText -split "`n")) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if ($inPaths -and $line -match '^\S') { break }
    if (-not $inPaths) { continue }
    if ($line -match '^    (get|post|put|delete|patch):\s*$') { $operations++ }
}
if ([int]$report.contract.openApiOperations -ne $operations) {
    $problems += ('report says contract.openApiOperations=' + $report.contract.openApiOperations + ' but the contract declares ' + $operations)
}

# oracle vector groups (from the checked-in fixture)
$vectorsPath = Join-Path $root 'evals\draw-vectors.json'
if (Test-Path -LiteralPath $vectorsPath -PathType Leaf) {
    $vectors = ([System.IO.File]::ReadAllText($vectorsPath) | ConvertFrom-Json)
    $groups = [int]$vectors.vectorCount * 2
    if ([int]$report.oracle.groups -ne $groups) {
        $problems += ('report says oracle.groups=' + $report.oracle.groups + ' but the fixture holds ' + $groups + ' groups')
    }
}

Write-Host ('local acceptance freshness check: gate=' + $report.gate.steps + ' steps, java=' + $report.javaTests.run + ' tests, operations=' + $report.contract.openApiOperations + ', oracle=' + $report.oracle.groups)
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stale value(s) in the acceptance report')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: run scripts/run-gate.ps1 then scripts/build-local-acceptance-report.ps1 (never edit the report by hand).'
    exit 1
}
Write-Host 'OK: the acceptance report matches the current measurements'
exit 0
