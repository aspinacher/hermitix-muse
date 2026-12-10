param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-oracle-fixture-integrity.ps1 - the oracle baseline must stay complete and consumed on both ends (2026-12-10)
#
# Purpose: "same seed, same order, same pool => byte-identical result" is the core reproducibility promise,
#   and its only baseline is the two vector fixtures under evals/. A first audit (2026-12-10) found the
#   fixtures healthy but UNGUARDED: the repository documents "2160 groups" in several places, yet nothing
#   verified that both families still exist, still hold the same number of vectors, still share the same
#   material fixture description, or that BOTH ends still replay them. Deleting one side's replay would
#   silently downgrade the promise from "verified on both ends" to "verified on one end" while every
#   document kept claiming the stronger statement.
#
# This check requires:
#   * both fixture files exist and parse;
#   * each family declares vectorCount == the number of vectors it carries;
#   * the two families use the SAME materialFields description (they must describe one shared fixture);
#   * the server-side oracle test reads BOTH files;
#   * the rust-side oracle test reads BOTH files (so the offline engine is checked against the same
#     baseline the server produced).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-oracle-fixture-integrity.ps1
# Exit: 0 = the oracle baseline is complete and consumed on both ends; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$families = @(
    @{ Name = 'uniform'; File = 'evals\draw-vectors.json'; ServerNeedle = 'draw-vectors.json'; RustNeedle = 'draw-vectors.json' },
    @{ Name = 'preference'; File = 'evals\preference-draw-vectors.json'; ServerNeedle = 'preference-draw-vectors.json'; RustNeedle = 'preference-draw-vectors.json' }
)

$materialFields = @{}
$totalVectors = 0
foreach ($family in $families) {
    $path = Join-Path $root $family.File
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $problems += ('oracle fixture missing: ' + $family.File)
        continue
    }
    $text = [System.IO.File]::ReadAllText($path)
    try { $json = $text | ConvertFrom-Json } catch { $problems += ('oracle fixture is not valid JSON: ' + $family.File); continue }
    if ($json.PSObject.Properties.Name -notcontains 'vectorCount') { $problems += ($family.File + ' does not declare vectorCount'); continue }
    if ($json.PSObject.Properties.Name -notcontains 'vectors') { $problems += ($family.File + ' has no vectors array'); continue }
    $declared = [int]$json.vectorCount
    $actual = @($json.vectors).Count
    if ($declared -ne $actual) { $problems += ($family.File + ' declares vectorCount ' + $declared + ' but carries ' + $actual + ' vectors') }
    if ($declared -lt 1000) { $problems += ($family.File + ' holds only ' + $declared + ' vectors (the baseline requires at least 1000 per family)') }
    $totalVectors += $actual
    if ($json.PSObject.Properties.Name -contains 'materialFields') { $materialFields[$family.Name] = [string]$json.materialFields }
}

if ($materialFields.Count -eq 2) {
    $uniformFields = $materialFields['uniform']
    $preferenceFields = $materialFields['preference']
    if ($uniformFields -ne $preferenceFields) {
        $problems += 'the two oracle families describe different material fixtures (materialFields differs) - they must share one fixture'
    }
}

# Both ends must consume both families.
$consumers = @(
    @{ Label = 'server oracle test'; Path = Join-Path $root 'server\src\test\java\com\hermitix\muse\service\DrawVectorOracleTest.java' },
    @{ Label = 'rust oracle test'; Path = Join-Path $root 'crates\muse-core\tests\oracle_vectors.rs' }
)
foreach ($consumer in $consumers) {
    if (-not (Test-Path -LiteralPath $consumer.Path -PathType Leaf)) { $problems += ('oracle consumer missing: ' + $consumer.Label); continue }
    $text = [System.IO.File]::ReadAllText($consumer.Path)
    foreach ($family in $families) {
        if (-not $text.Contains($family.RustNeedle) -and -not $text.Contains($family.ServerNeedle)) {
            $problems += ($consumer.Label + ' does not read ' + $family.File + ' - the baseline would only be replayed on one side')
        }
    }
}

Write-Host ('oracle fixture integrity check: ' + $families.Count + ' families, ' + $totalVectors + ' vectors, ' + $consumers.Count + ' consumers verified')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' oracle baseline problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: regenerate the fixtures with the server oracle test, then re-run the gate.'
    exit 1
}
Write-Host 'OK: the oracle baseline is complete and replayed on both ends'
exit 0
