param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-script-index-coverage.ps1 - every script must appear in the runbook script index (2026-12-10)
#
# Purpose: docs/交付成果/发布运行手册.md is the only catalog of the repository's tools. Two scripts had
#   drifted out of it: build-local-acceptance-report.ps1 (the generator behind the local acceptance
#   report that README points readers to) and mysql-soak.sh (the real-MySQL soak whose evidence is
#   archived and whose result the evaluation plan claims as verified). A reader following the manual
#   could not find either tool. The existing check-gate-scripts-documented.ps1 only covers the CHECK
#   scripts the gate invokes, so deployment, migration, report and load-test tools were never covered.
#
# This check requires every .ps1 / .py / .sh file under scripts/ to be mentioned in the runbook, and
# additionally requires the runbook's own script-count line to agree with the real file count.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-script-index-coverage.ps1
# Exit: 0 = every script is documented; 1 = N undocumented scripts listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$scriptDir = Join-Path $root 'scripts'
# The runbook may be split into volumes, so the whole family (发布运行手册*.md) is the catalogue.
$runbookFiles = @(Get-ChildItem (Join-Path $root 'docs\交付成果') -Recurse -File -Filter '发布运行手册*.md' | Where-Object { $_.Name -notlike '*索引*' } | Sort-Object FullName)
if ($runbookFiles.Count -eq 0) { throw 'release runbook missing' }
$runbookPath = $runbookFiles[0].FullName
$runbook = ($runbookFiles | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName) }) -join [char]10
if (-not (Test-Path -LiteralPath $runbookPath -PathType Leaf)) { throw 'release runbook missing' }

$scripts = @(Get-ChildItem -LiteralPath $scriptDir -File | Where-Object { $_.Extension -in @('.ps1', '.py', '.sh') } | Sort-Object Name)
$problems = @()
foreach ($script in $scripts) {
    if (-not $runbook.Contains($script.Name)) {
        $problems += ('script is not listed in the release runbook: ' + $script.Name)
    }
}

# The runbook states how many scripts live in scripts/; that number must match the file system.
$countMatch = [regex]::Match($runbook, 'scripts/\s*共\s*(\d+)\s*个')
if (-not $countMatch.Success) {
    $problems += 'release runbook does not state the script count (no "scripts/ 共 N 个" line)'
} else {
    $stated = [int]$countMatch.Groups[1].Value
    if ($stated -ne $scripts.Count) {
        $problems += ('release runbook states scripts/ holds ' + $stated + ' files but there are ' + $scripts.Count)
    }
}

Write-Host ('script index coverage check: ' + $scripts.Count + ' script file(s) verified against the release runbook')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' script(s) are undocumented')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: add the script to the runbook script index (docs/交付成果/发布运行手册.md) and update the script count.'
    exit 1
}
Write-Host 'OK: every script is listed in the release runbook'
exit 0
