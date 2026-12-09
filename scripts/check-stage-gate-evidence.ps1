Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-stage-gate-evidence.ps1 - stage-gate claims must point at evidence that is IN the repository (2026-12-10)
#
# Purpose: the stage-gate review (docs/评审记录/阶段门评审.md) claims G6 load testing, G6 security
#   red-team cases, G7 artifact hashes and (as of this session) the remote deploy test are "measured".
#   But .gitignore excludes artifacts/, so every one of those evidence files lived ONLY in one
#   machine's working tree: a fresh clone could not verify any of the claims. The paths in the review
#   also omitted the artifacts/ prefix, so even the local reader could not resolve them.
#   This check requires every evidence path named in the stage-gate review to EXIST and to be
#   TRACKED by git, so a "measured" conclusion always ships with verifiable evidence.
#
# Note: the first statement is intentionally NOT a comment -- some file-editing helpers strip a
#   leading '#' from the first line, which would break the script with a confusing parse error.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-stage-gate-evidence.ps1
# Exit: 0 = every referenced evidence file exists and is tracked; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$reviewPath = Join-Path $root 'docs\评审记录\阶段门评审.md'
if (-not (Test-Path -LiteralPath $reviewPath -PathType Leaf)) { throw 'stage gate review missing' }
$review = [System.IO.File]::ReadAllText($reviewPath)

$problems = @()
$seen = New-Object System.Collections.Generic.HashSet[string]

# Evidence-like paths: anything that looks like a report file under evals/ or artifacts/.
foreach ($match in [regex]::Matches($review, '(?:evals|artifacts)[/\\][A-Za-z0-9_./\\-]+\.(?:json|log|txt)')) {
    $relative = $match.Value -replace '\\', '/'
    if (-not $seen.Add($relative)) { continue }
    $absolute = Join-Path $root ($relative -replace '/', '\')
    if (-not (Test-Path -LiteralPath $absolute -PathType Leaf)) {
        $problems += ('stage gate review references a missing evidence file: ' + $relative)
        continue
    }
    $tracked = @(& git -c ("safe.directory=" + $root) -C $root ls-files -- $relative)
    if ($LASTEXITCODE -ne 0) { throw ('git ls-files failed for ' + $relative) }
    if ($tracked.Count -eq 0) {
        $problems += ('stage gate review references evidence that is NOT tracked by git (not reproducible for a fresh clone): ' + $relative)
    }
}

Write-Host ('stage gate evidence check: ' + $seen.Count + ' evidence path(s) referenced by the review')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' evidence reference(s) are not verifiable')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: archive the evidence under evals/reports/ (tracked by git) and point the review at that path.'
    exit 1
}
Write-Host 'OK: every stage-gate evidence reference exists and is tracked by git'
exit 0
