param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-release-runbook-claims.ps1 - the release runbook must match the real scripts (2026-12-10)
#
# Purpose: docs/交付成果/发布运行手册.md is the document a human follows when publishing. It had
#   drifted badly: it still said the gate had "twelve steps" (it has 32), that version unification
#   touched "four files" (it touches six), that the CHANGELOG section must live in the root file
#   (the CHANGELOG is layered now and the script locates the volume that holds it), it indexed only
#   ~15 of the 48 scripts, and it contradicted itself about rollback targets (it announced 0.3.0 as
#   released at the top, then said 0.1.0 was the first version with no rollback package).
#   Following such a runbook during a release is how you waste a release window.
#
# What this check enforces:
#   1. every scripts/... path the runbook mentions must exist;
#   2. every -Switch it lists for release-muse.ps1 must be a real parameter of that script;
#   3. the gate step count the runbook claims must equal the number of Invoke-Step calls in
#      verify-muse.ps1 (counted from the source, never hard-coded here);
#   4. the gate step NAMES the runbook lists must all exist in verify-muse.ps1.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-release-runbook-claims.ps1
# Exit: 0 = the runbook matches the scripts; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
# The runbook may be split into volumes when it grows past the document size cap, so the family
# (发布运行手册*.md) is read as one document.
$runbookFiles = @(Get-ChildItem (Join-Path $root 'docs\交付成果') -Recurse -File -Filter '发布运行手册*.md' | Where-Object { $_.Name -notlike '*索引*' } | Sort-Object FullName)
if ($runbookFiles.Count -eq 0) { throw 'release runbook missing' }
$runbook = ($runbookFiles | ForEach-Object { [System.IO.File]::ReadAllText($_.FullName) }) -join [char]10
$problems = @()

# 1. Referenced scripts must exist.
$scriptRefs = New-Object System.Collections.Generic.HashSet[string]
foreach ($match in [regex]::Matches($runbook, 'scripts[/\\][A-Za-z0-9_.-]+\.(?:ps1|py|sh)')) {
    $relative = $match.Value -replace '\\', '/'
    if (-not $scriptRefs.Add($relative)) { continue }
    $absolute = Join-Path $root ($relative -replace '/', '\')
    if (-not (Test-Path -LiteralPath $absolute -PathType Leaf)) {
        $problems += ('runbook references a missing script: ' + $relative)
    }
}

# 2. The release script parameters the runbook lists must really exist.
$releaseScript = Join-Path $root 'scripts\release-muse.ps1'
$releaseSource = [System.IO.File]::ReadAllText($releaseScript)
$declared = @()
foreach ($match in [regex]::Matches($releaseSource, '\[(?:switch|string)\]\$(?:([A-Za-z0-9_]+))')) {
    $declared += $match.Groups[1].Value
}
$switchSection = [regex]::Match($runbook, '可选开关：([^。]+)。').Groups[1].Value
foreach ($match in [regex]::Matches($switchSection, '-([A-Za-z0-9_]+)')) {
    $name = $match.Groups[1].Value
    if ($declared -notcontains $name) {
        $problems += ('runbook lists a release switch that release-muse.ps1 does not support: -' + $name)
    }
}

# 3. The claimed gate step count must equal the real number of Invoke-Step calls.
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$actualSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '([^']+)'"))
$actualCount = $actualSteps.Count
$actualNames = @()
foreach ($match in $actualSteps) { $actualNames += $match.Groups[1].Value }
$claimed = [regex]::Match($runbook, '门禁\s*(\d+)\s*步').Groups[1].Value
if ([string]::IsNullOrWhiteSpace($claimed)) {
    $problems += 'runbook does not state how many gate steps there are'
} elseif ([int]$claimed -ne $actualCount) {
    $problems += ('runbook claims ' + $claimed + ' gate steps but verify-muse.ps1 actually runs ' + $actualCount)
}

# 4. Every gate step must be mentioned exactly once: a missing step means the runbook hides it,
#    a repeated step means the table is wrong (the hand-written 2-column table once listed
#    doc-sections twice and therefore covered only 31 of the 32 real steps).
$listedAll = @()
foreach ($match in [regex]::Matches($runbook, '`([a-z][a-z0-9-]+)`')) {
    $name = $match.Groups[1].Value
    if ($actualNames -contains $name) { $listedAll += $name }
}
$duplicates = @($listedAll | Group-Object | Where-Object { $_.Count -gt 1 } | ForEach-Object { $_.Name })
if ($duplicates.Count -gt 0) {
    $problems += ('runbook lists these gate steps more than once: ' + ($duplicates -join ', '))
}
$listed = New-Object System.Collections.Generic.HashSet[string]
foreach ($name in $listedAll) { $listed.Add($name) | Out-Null }
$missingSteps = @($actualNames | Where-Object { -not $listed.Contains($_) })
if ($missingSteps.Count -gt 0) {
    $problems += ('runbook does not mention these gate steps: ' + ($missingSteps -join ', '))
}

Write-Host ('release runbook claims check: ' + $scriptRefs.Count + ' script path(s), ' + $declared.Count + ' release parameter(s), ' + $actualCount + ' gate step(s) verified')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' runbook claim(s) do not match the scripts')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update docs/交付成果/发布运行手册.md to match the scripts.'
    exit 1
}
Write-Host 'OK: the release runbook matches the scripts'
exit 0
