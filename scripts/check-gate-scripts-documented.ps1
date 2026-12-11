param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-gate-scripts-documented.ps1 - every check script the gate runs must be in the runbook index (2026-12-10)
#
# Purpose: the release runbook carries the script index that a new operator consults. Three gate check
#   scripts (check-openapi-endpoint-coverage, check-endpoint-test-coverage, check-client-endpoint-usage)
#   had been added to the gate but never to that index, so the runbook silently under-described what
#   the gate actually enforces. The runbook claims check verifies "step count / switches / script
#   paths", but it only verified scripts the runbook MENTIONED -- never the reverse direction.
#
# This check closes that direction: every check script invoked by scripts/verify-muse.ps1 must appear in
# docs/交付成果/发布运行手册.md. Adding a gate check therefore forces the runbook to mention it.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-gate-scripts-documented.ps1
# Exit: 0 = every gate check script is documented; 1 = N undocumented scripts listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$gatePath = Join-Path $root 'scripts\verify-muse.ps1'
# The release runbook is split into volumes when it grows past the document size cap, so the family
# (发布运行手册*.md, excluding the index) is the document that must document every gate check.
if (-not (Test-Path -LiteralPath $gatePath -PathType Leaf)) { throw ('required file missing: ' + $gatePath) }
$runbookFiles = @(Get-ChildItem (Join-Path $root 'docs\交付成果') -Recurse -File -Filter '发布运行手册*.md' | Where-Object { $_.Name -notlike '*索引*' } | Sort-Object FullName)
if ($runbookFiles.Count -eq 0) { throw 'required file missing: docs\交付成果\发布运行手册*.md' }
$gate = [System.IO.File]::ReadAllText($gatePath)
$runbook = ($runbookFiles | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName) }) -join [char]10

$scripts = @()
foreach ($match in [regex]::Matches($gate, 'check-[a-z0-9-]+\.ps1')) {
    if ($scripts -notcontains $match.Value) { $scripts += $match.Value }
}

# The runbook is the RELEASE OPERATING MANUAL. Batch-by-batch notes belong in the stage summary and
# the handover volumes -- they leaked in twice already (each time pushing the runbook past the byte
# cap), so the shape is asserted here as well as the script inventory below.
$batchSection = [regex]::Match($runbook, '(?m)^###\s+\d+\.\d+\s+第[一二三四五六七八九十]+批')
$problems = @()
if ($batchSection.Success) {
    $problems += ('release runbook contains batch-by-batch notes (' + $batchSection.Value.Trim() + '); they belong in the stage summary and handover volumes')
}
foreach ($script in $scripts) {
    if (-not $runbook.Contains($script)) {
        $problems += ('gate check script is not in the release runbook index: ' + $script)
    }
}

Write-Host ('gate scripts documented check: ' + $scripts.Count + ' gate check script(s) verified against the runbook index')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' gate check script(s) are undocumented')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: add the script to the runbook script index (docs/交付成果/发布运行手册.md).'
    exit 1
}
Write-Host 'OK: every gate check script appears in the release runbook index'
exit 0
