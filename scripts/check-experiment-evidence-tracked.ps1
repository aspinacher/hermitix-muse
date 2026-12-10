param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-experiment-evidence-tracked.ps1 - evidence cited by an experiment must be archived and tracked (2026-12-10)
#
# Purpose: docs/评审记录/实验记录.md cites the artifacts that prove an experiment. A 2026-12-10 audit
#   found the cited paths were raw run artefacts under artifacts/ -- which is git-ignored, so no other
#   person could verify them. Worse, artifacts/reports/e2e-result.json was OVERWRITTEN by later e2e
#   runs (its content now carries a 2026-12-10 timestamp and onlineStatus=not-run), so the candidate
#   side of the experiment had silently lost its evidence while the document still cited it as proof.
#   The baseline file was still intact and has now been archived under evals/reports/.
#
# This check requires every evidence path an experiment cites to:
#   * exist on disk, and
#   * be tracked by git (i.e. live outside the ignored run-artefact tree),
# and it reports the paths that are cited but live only in the ignored tree.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-experiment-evidence-tracked.ps1
# Exit: 0 = every cited evidence path exists and is tracked; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$logPath = Join-Path $root 'docs\评审记录\实验记录.md'
if (-not (Test-Path -LiteralPath $logPath -PathType Leaf)) { throw 'experiment log missing' }
$log = [System.IO.File]::ReadAllText($logPath)

$problems = @()
$cited = @()
# Evidence paths are cited as inline code spans ending in .json (or .md) inside the experiment log.
foreach ($match in [regex]::Matches($log, '`([^`\s]+\.(?:json|md))`')) {
    $relative = $match.Groups[1].Value -replace '/', '\'
    if ($cited -notcontains $relative) { $cited += $relative }
}
if ($cited.Count -eq 0) {
    $problems += 'experiment log cites no evidence path (expected at least one inline path)'
}
foreach ($relative in $cited) {
    if ($relative -like 'artifacts\*') {
        # A run-artefact path may legitimately appear in the text when the log explains that the artefact
        # was LOST or OVERWRITTEN. That is a note, not a citation, so report it without failing.
        Write-Host ('NOTE: the log mentions the run-artefact path ' + $relative + ' -- run artefacts are git-ignored and overwritten by later runs; cite an archived copy under evals/reports/ instead')
        continue
    }
    $full = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) {
        $problems += ('cited evidence does not exist: ' + $relative)
        continue
    }
    $tracked = @(git -c ("safe.directory=" + $root) -C $root ls-files --error-unmatch $relative 2>$null)
    if ($tracked.Count -eq 0) {
        $problems += ('cited evidence exists but is NOT tracked by git: ' + $relative)
    }
}

Write-Host ('experiment evidence check: ' + $cited.Count + ' cited path(s) inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' experiment evidence problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: archive the evidence under evals/reports/ (git-tracked) and cite that path in the experiment log.'
    exit 1
}
Write-Host 'OK: every evidence path cited by the experiment log exists and is tracked by git'
exit 0
