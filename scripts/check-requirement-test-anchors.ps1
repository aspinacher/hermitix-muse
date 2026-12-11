param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-requirement-test-anchors.ps1 - the acceptance test anchors in the matrix must exist (2026-12-11)
#
# Purpose: docs/评审记录/需求验证矩阵-2026-12-06.md records, for every requirement, the evidence that it is
#   verified. Until 2026-12-11 that evidence was prose ("Java 工程/归档单测", "E2E projectChannel passed"),
#   so nothing could tell whether the named test still existed. Deleting or renaming an acceptance test would
#   leave the matrix claiming "T 通过" and the requirement would silently lose its verification.
#
#   The matrix now carries a machine-checkable column: the acceptance test anchor (TestClass::testMethod for
#   JUnit, file::function for Rust). This check verifies that every anchor still exists in the test sources, so the
#   requirement -> implementation -> test chain cannot silently break.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-requirement-test-anchors.ps1
# Exit: 0 = every declared anchor exists; 1 = N missing anchors listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$matrix = Join-Path $root 'docs\评审记录\需求验证矩阵-2026-12-06.md'
if (-not (Test-Path -LiteralPath $matrix -PathType Leaf)) {
    Write-Host 'FAILED: the requirement verification matrix is missing'
    exit 1
}

# Collect every test source text so an anchor can be looked up in one place.
$testText = [System.Collections.Generic.List[string]]::new()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\test\java') -Recurse -File -Filter '*.java')) {
    $testText.Add([System.IO.File]::ReadAllText($file.FullName))
}
foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -File -Filter '*.rs')) {
    $testText.Add([System.IO.File]::ReadAllText($file.FullName))
}
foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -File -Filter '*.rs')) {
    $testText.Add([System.IO.File]::ReadAllText($file.FullName))
}
$all = $testText -join "`n"

# The gate script itself is read so a check-script anchor can be verified as "actually invoked by the gate".
$gatePath = Join-Path $root 'scripts\verify-muse.ps1'
$gateText = if (Test-Path -LiteralPath $gatePath -PathType Leaf) { [System.IO.File]::ReadAllText($gatePath) } else { '' }

$anchorCount = 0
foreach ($line in [System.IO.File]::ReadAllLines($matrix)) {
    if ($line -notmatch '^\|\s*[A-Z]{3,4}-\d+') { continue }
    $requirement = [regex]::Match($line, '[A-Z]{3,4}-\d+').Value
    # A requirement row must state either a machine-checkable anchor or an explicit "no automation anchor" note
    # (demonstration or analysis requirements are verified by the user's walkthrough, not by a test).
    $hasAnchor = ($line -match '::') -or ($line -match 'check-[a-z0-9-]+\.ps1')
    $hasNote = $line.Contains('无自动化锚点')
    if (-not $hasAnchor -and -not $hasNote) {
        $problems += ($requirement + ' states no acceptance test anchor and no explicit 无自动化锚点 note')
        continue
    }
    if ($hasNote) { continue }
    # Anchors look like Class::method or file::function; take every such token in the row.
    # A gate check script is also a valid anchor (some requirements are verified by a machine check rather than by a
    # unit test, for example the accessible-name coverage or the public-repository sensitive-info scan). Such an
    # anchor must be a script that exists AND is actually invoked by the gate -- a script that is present but never
    # run would be a false anchor.
    foreach ($scriptMatch in [regex]::Matches($line, '(?<script>check-[a-z0-9-]+\.ps1)')) {
        $anchorCount++
        $scriptName = $scriptMatch.Groups['script'].Value
        $scriptPath = Join-Path $root ('scripts\' + $scriptName)
        if (-not (Test-Path -LiteralPath $scriptPath -PathType Leaf)) {
            $problems += ($requirement + ' declares the gate check ' + $scriptName + ' but that script does not exist')
            continue
        }
        if (-not $gateText.Contains($scriptName)) {
            $problems += ($requirement + ' declares the gate check ' + $scriptName + ' but the gate never invokes it (a check that is not run proves nothing)')
        }
    }
    foreach ($match in [regex]::Matches($line, '(?<cls>[A-Za-z_][A-Za-z0-9_]*(?:\.[A-Za-z0-9_]+)?)::(?<fn>[a-zA-Z_][A-Za-z0-9_]*)')) {
        $anchorCount++
        $class = $match.Groups['cls'].Value
        $function = $match.Groups['fn'].Value
        if ($all -notmatch ('(?m)(?:void|fn)\s+' + [regex]::Escape($function) + '\s*\(')) {
            $problems += ($requirement + ' declares the acceptance test ' + $class + '::' + $function + ' but no test function with that name exists')
            continue
        }
        # A JUnit anchor names the test class; a Rust anchor names the test file (prefs.rs::fn).
        if ($class -match '\.rs$') {
            $fileName = $class
            if (-not (Test-Path -LiteralPath (Join-Path $root ('apps\desktop\src\' + $fileName)) -PathType Leaf) -and
                -not (Test-Path -LiteralPath (Join-Path $root ('crates\muse-cli\src\' + $fileName)) -PathType Leaf) -and
                -not (Test-Path -LiteralPath (Join-Path $root ('crates\muse-core\src\' + $fileName)) -PathType Leaf)) {
                $problems += ($requirement + ' declares the acceptance test ' + $class + '::' + $function + ' but the test file ' + $fileName + ' does not exist')
            }
        } elseif ($class -notmatch '\.java$' -and $all -notmatch ('class\s+' + [regex]::Escape($class) + '\b')) {
            $problems += ($requirement + ' declares the acceptance test ' + $class + '::' + $function + ' but the test class ' + $class + ' does not exist')
        }
    }
}

if ($anchorCount -eq 0) {
    $problems += 'the matrix declares no acceptance test anchor (the 验收测试锚点 column is missing)'
}

Write-Host ('requirement test anchor check: ' + $anchorCount + ' anchor(s) declared in the matrix verified against the test sources')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' missing anchor(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: restore or rename the test, or update the matrix anchor to the test that actually exists.'
    exit 1
}
Write-Host 'OK: every acceptance test anchor in the requirement matrix still exists'
exit 0
