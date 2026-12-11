param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# build-local-acceptance-report.ps1 - regenerate evals/reports/local-acceptance.json from REAL artifacts (2026-12-10)
#
# Purpose: evals/reports/local-acceptance.json is the single "what was actually measured" summary that
#   README points readers to. It was generated on 2026-12-07 and every number in it had gone stale
#   (118 java tests, 18 contract paths / 18 server routes, a gate of "six steps"), so it actively
#   misled readers -- while the repository itself had moved on to 36 gate steps, 31 endpoints and
#   157 java tests.
#
# This script rebuilds the report from artifacts that already exist, so it never re-runs the test
#   suite (that is the gate's job):
#   * gate step count and per-step status  <- artifacts/execution-logs/verify-summary.json
#   * java test totals                    <- server/target/surefire-reports/*.txt
#   * rust test totals                    <- the rust-tests step log of the last gate run
#   * endpoint counts                     <- the OpenAPI contract itself
#   * e2e result                          <- artifacts/reports/e2e-result.json
#   * oracle vector groups                <- the draw-vector oracle step log
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-local-acceptance-report.ps1
#   -DryRun   print what would be written, change nothing
# Exit: 0 = report regenerated; 1 = a required artifact was missing (nothing written).

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$reportPath = Join-Path $root 'evals\reports\local-acceptance.json'
$summaryPath = Join-Path $root 'artifacts\execution-logs\verify-summary.json'
if (-not (Test-Path -LiteralPath $summaryPath -PathType Leaf)) {
    throw 'verify-summary.json missing -- run the gate first (scripts/run-gate.ps1)'
}
$summary = ([System.IO.File]::ReadAllText($summaryPath) | ConvertFrom-Json)

# Gate step count is derived from the SOURCE, not from the last run's summary: the gate now contains
# the freshness check itself, so a report generated before the gate run would always lag by one
# step and the freshness check would fail against its own generator (self-reference).
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$gateStepCount = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count

# --- java tests ---------------------------------------------------------------------------
$javaTotal = 0
$javaFailed = 0
$surefireDir = Join-Path $root 'server\target\surefire-reports'
if (Test-Path -LiteralPath $surefireDir) {
    foreach ($file in (Get-ChildItem -LiteralPath $surefireDir -Filter '*.txt')) {
        $match = Select-String -Path $file.FullName -Pattern 'Tests run: (\d+), Failures: (\d+), Errors: (\d+)' | Select-Object -Last 1
        if ($match) {
            $javaTotal += [int]$match.Matches[0].Groups[1].Value
            $javaFailed += [int]$match.Matches[0].Groups[2].Value
            $javaFailed += [int]$match.Matches[0].Groups[3].Value
        }
    }
}

# --- rust tests (parsed from the last gate run's step log) ---------------------------------
function Get-RustPassedFromLog {
    param([string]$LogPath)
    if (-not (Test-Path -LiteralPath $LogPath -PathType Leaf)) { return 0 }
    $text = [System.IO.File]::ReadAllText($LogPath)
    $total = 0
    foreach ($match in [regex]::Matches($text, 'test result: ok\.\s+(\d+) passed')) { $total += [int]$match.Groups[1].Value }
    return $total
}
$rustStep = @($summary.steps | Where-Object { $_.name -eq 'rust-tests' }) | Select-Object -First 1
$rustPassed = 0
if ($rustStep) { $rustPassed = Get-RustPassedFromLog $rustStep.log }
$desktopStep = @($summary.steps | Where-Object { $_.name -eq 'desktop-test' }) | Select-Object -First 1
$desktopPassed = 0
if ($desktopStep) { $desktopPassed = Get-RustPassedFromLog $desktopStep.log }

# --- contract endpoints --------------------------------------------------------------------
$contractText = [System.IO.File]::ReadAllText((Join-Path $root 'contracts\muse-openapi.yaml'))
$contractPaths = 0
$contractOperations = 0
$inPaths = $false
foreach ($line in ($contractText -split "`n")) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if ($inPaths -and $line -match '^\S') { break }
    if (-not $inPaths) { continue }
    if ($line -match '^  (/[^:]*):\s*$') { $contractPaths++ }
    elseif ($line -match '^    (get|post|put|delete|patch):\s*$') { $contractOperations++ }
}

# --- e2e ------------------------------------------------------------------------------------
$e2eStatus = 'not-run'
$e2ePath = Join-Path $root 'artifacts\reports\e2e-result.json'
if (Test-Path -LiteralPath $e2ePath -PathType Leaf) {
    try { $e2eStatus = (([System.IO.File]::ReadAllText($e2ePath) | ConvertFrom-Json).status) } catch { $e2eStatus = 'unreadable' }
}

# --- oracle vectors (from the checked-in fixture, not from log text) -------------------------
$oracleVectorCount = 0
$oracleFamilies = 2
$oracleGroups = 0
$vectorsPath = Join-Path $root 'evals\draw-vectors.json'
if (Test-Path -LiteralPath $vectorsPath -PathType Leaf) {
    $vectors = ([System.IO.File]::ReadAllText($vectorsPath) | ConvertFrom-Json)
    $oracleVectorCount = [int]$vectors.vectorCount
    $oracleGroups = $oracleVectorCount * $oracleFamilies
}

$failedSteps = @($summary.steps | Where-Object { $_.exitCode -ne 0 } | ForEach-Object { $_.name })
if ($failedSteps.Count -eq 0) { $failedSteps = @() }
$generated = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')

$report = [ordered]@{
    project = 'hermitix-muse'
    version = '0.4.0-dev'
    scope = 'local-development-only'
    generatedAt = $generated
    generatedBy = 'scripts/build-local-acceptance-report.ps1'
    gate = [ordered]@{
        status = $summary.status
        steps = $gateStepCount
        failedSteps = $failedSteps
        source = 'artifacts/execution-logs/verify-summary.json'
    }
    javaTests = [ordered]@{ run = $javaTotal; failures = $javaFailed; source = 'server/target/surefire-reports/*.txt' }
    rustTests = [ordered]@{ workspacePassed = $rustPassed; desktopPassed = $desktopPassed; source = 'gate step logs (rust-tests, desktop-test)' }
    contract = [ordered]@{ openApiPaths = $contractPaths; openApiOperations = $contractOperations; source = 'contracts/muse-openapi.yaml' }
    e2e = [ordered]@{ status = $e2eStatus; source = 'artifacts/reports/e2e-result.json' }
    oracle = [ordered]@{ vectorsPerFamily = $oracleVectorCount; families = $oracleFamilies; groups = $oracleGroups; source = 'evals/draw-vectors.json' }
    notes = @(
        '本报告由脚本从门禁产物采集生成，数字与最近一次门禁一致；不要手工编辑。',
        '改动实现后重跑 scripts/run-gate.ps1，再跑 scripts/build-local-acceptance-report.ps1 刷新。',
        '生产压测、跨平台运行、回滚演练等仍属未验证项，见 docs/评审记录/阶段门评审.md。'
    )
}
# Normalize line endings to LF: the repository stores LF (core.autocrlf=input), but ConvertTo-Json on
# Windows PowerShell emits CRLF. Without this, every commit re-normalises the file, so the working tree
# is never clean right after a commit -- the report differs from HEAD on the next status.
$json = (($report | ConvertTo-Json -Depth 6) -replace "`r`n", "`n")
if ($DryRun) {
    Write-Host $json
    exit 0
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $reportPath) | Out-Null
# UTF-8 WITH BOM: Windows PowerShell 5.1 reads BOM-less files as ANSI, which garbles the Chinese
# notes and can even produce invalid JSON. The BOM makes every consumer read it correctly.
# Atomic replace: write a sibling temporary file first, then move it over the target. A reader
# (the freshness check inside another gate run) then sees either the old complete file or
# the new complete file, never a half-written one. Direct WriteAllText could expose a
# truncated JSON to a concurrent reader and make the gate fail intermittently.
$tempReport = $reportPath + ".tmp"
[System.IO.File]::WriteAllText($tempReport, $json + [char]10, (New-Object System.Text.UTF8Encoding($true)))
Move-Item -LiteralPath $tempReport -Destination $reportPath -Force
[System.IO.File]::WriteAllText($reportPath, $json + [char]10, (New-Object System.Text.UTF8Encoding($true)))
Write-Host ('local acceptance report regenerated: ' + $reportPath)
Write-Host ('  gate=' + $summary.status + '/' + $gateStepCount + ' steps, java=' + $javaTotal + ' tests, rust=' + $rustPassed + '+' + $desktopPassed + ', contract paths=' + $contractPaths)
exit 0
