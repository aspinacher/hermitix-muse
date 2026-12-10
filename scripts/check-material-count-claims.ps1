param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-material-count-claims.ps1 - README, data card and the server assertion must agree (2026-12-10)
#
# Purpose: the corpus size (2438 materials) was quoted in README and in the G2 data card, but NOTHING
#   verified it -- the only proof was two documents agreeing with each other. A corpus change (new
#   seed batch, changed fallback strategy, removed material) would have silently made every public
#   number wrong. Measured on a fresh H2 database (2026-12-10): total 2438, eleven categories with
#   200 each and historical-figure with 238.
#
#   The number now lives in three places and this check requires all three to agree:
#     * README.md                                  (what a reader sees)
#     * docs/数据资料/数据卡.md                      (the G2 data card)
#     * MuseHttpServerTest.materialCorpusSizeIsStable (the executable truth; the java-tests gate step
#       fails as soon as the corpus really changes)
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-material-count-claims.ps1
# Exit: 0 = all three agree; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$readmePath = Join-Path $root 'README.md'
$cardPath = Join-Path $root 'docs\数据资料\数据卡.md'
$testPath = Join-Path $root 'server\src\test\java\com\hermitix\muse\MuseHttpServerTest.java'
foreach ($required in @($readmePath, $cardPath, $testPath)) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf)) { throw ('required file missing: ' + $required) }
}
$readme = [System.IO.File]::ReadAllText($readmePath)
$card = [System.IO.File]::ReadAllText($cardPath)
$test = [System.IO.File]::ReadAllText($testPath)

$problems = @()

function Get-DeclaredCount {
    param([string]$Text, [string]$Label)
    $match = [regex]::Match($Text, '(\d{3,5})')
    if (-not $match.Success) { $problems.Add($Label + ' does not state a corpus size'); return 0 }
    return [int]$match.Groups[1].Value
}

# README: the corpus sentence is the first 3-to-5 digit number in the file.
$readmeMatch = [regex]::Match($readme, '合计\s*(\d{3,5})\s*条离线素材')
if (-not $readmeMatch.Success) { $readmeMatch = [regex]::Match($readme, '(\d{3,5})\s*条离线素材') }
if (-not $readmeMatch.Success) {
    $problems += 'README does not state the corpus size (no "N 条离线素材" found)'
    $readmeCount = 0
} else {
    $readmeCount = [int]$readmeMatch.Groups[1].Value
}

# Data card: the anchor line states 总数 **2438**.
$cardMatch = [regex]::Match($card, '总数\s*\*\*(\d{3,5})\*\*')
if (-not $cardMatch.Success) {
    $problems += 'data card does not state the corpus total (no "总数 **N**" found)'
    $cardCount = 0
} else {
    $cardCount = [int]$cardMatch.Groups[1].Value
}

# Server assertion: assertEquals(2438L, ...).
$testMatch = [regex]::Match($test, 'assertEquals\((\d{3,5})L,\s*page\.get\("data"\)')
if (-not $testMatch.Success) {
    $problems += 'server assertion does not pin the corpus total (no assertEquals(NL, page.get("data") found)'
    $testCount = 0
} else {
    $testCount = [int]$testMatch.Groups[1].Value
}

if ($readmeCount -gt 0 -and $cardCount -gt 0 -and $readmeCount -ne $cardCount) {
    $problems += ('README says ' + $readmeCount + ' materials but the data card says ' + $cardCount)
}
if ($readmeCount -gt 0 -and $testCount -gt 0 -and $readmeCount -ne $testCount) {
    $problems += ('README says ' + $readmeCount + ' materials but the server assertion pins ' + $testCount)
}
if ($cardCount -gt 0 -and $testCount -gt 0 -and $cardCount -ne $testCount) {
    $problems += ('the data card says ' + $cardCount + ' materials but the server assertion pins ' + $testCount)
}

Write-Host ('material count claims check: README=' + $readmeCount + ', data card=' + $cardCount + ', server assertion=' + $testCount)
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' corpus size claim(s) disagree')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: change the corpus first, then update README, the data card and the server assertion together.'
    exit 1
}
Write-Host 'OK: README, the data card and the server assertion agree on the corpus size'
exit 0
