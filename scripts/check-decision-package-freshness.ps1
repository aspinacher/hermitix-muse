param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-decision-package-freshness.ps1 - the decision package must state CURRENT numbers (2026-12-10)
#
# Purpose: docs/评审记录/待裁定事项-2026-12-09.md is what the user reads before making product
#   decisions, so its "current facts" must not be stale. It had drifted twice: it still said "135 server
#   tests" (now 158) and "29 commits" (now 79), and it repeated the heading number 7 twice. A stale
#   decision package makes the user decide on facts that no longer hold.
#
# This check compares the numbers the package states against the real ones:
#   * server test count  <- surefire reports of the last run;
#   * commit count        <- git rev-list HEAD;
#   * gate step count     <- the Invoke-Step calls in scripts/verify-muse.ps1 (source-derived, so the
#                           check cannot invalidate itself the way a "last run" comparison would).
# Numbers that are merely absent are not failures (the package may not mention them), but a number
# that IS present and disagrees with reality is a failure.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-decision-package-freshness.ps1
# Exit: 0 = every stated number matches reality; 1 = N stale numbers listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$packagePath = Join-Path $root 'docs\评审记录\待裁定事项-2026-12-09.md'
if (-not (Test-Path -LiteralPath $packagePath -PathType Leaf)) { throw 'decision package missing' }
$package = [System.IO.File]::ReadAllText($packagePath)
$problems = @()

# --- server test count -------------------------------------------------------------------
$javaTotal = 0
$surefireDir = Join-Path $root 'server\target\surefire-reports'
if (Test-Path -LiteralPath $surefireDir) {
    foreach ($file in (Get-ChildItem -LiteralPath $surefireDir -Filter '*.txt')) {
        $match = Select-String -Path $file.FullName -Pattern 'Tests run: (\d+), Failures: (\d+), Errors: (\d+)' | Select-Object -Last 1
        if ($match) { $javaTotal += [int]$match.Matches[0].Groups[1].Value }
    }
}
if ($javaTotal -gt 0) {
    foreach ($match in [regex]::Matches($package, '服务端\s*\*\*?(\d+)\*\*?\s*测试')) {
        $stated = [int]$match.Groups[1].Value
        if ($stated -ne $javaTotal) {
            $problems += ('decision package states ' + $stated + ' server tests but the last run executed ' + $javaTotal)
        }
    }
}

# --- commit count -----------------------------------------------------------------------
# The package counts THIS session's commits (not the repository's whole history), so compare against
# the same baseline. The baseline commit is the first commit of the refactoring session; if it is not
# reachable (fresh clone, different history), skip this comparison instead of failing on a mismatch.
$sessionBase = 'e08de64'
$commitCount = 0
$baseCheck = & git -c ("safe.directory=" + $root) -C $root rev-parse --verify $sessionBase 2>$null
if ($LASTEXITCODE -eq 0 -and $baseCheck) {
    $commitCount = [int]((& git -c ("safe.directory=" + $root) -C $root rev-list --count ($sessionBase + '..HEAD')) | Select-Object -First 1)
}
if ($commitCount -gt 0) {
    # Match "累计 **79 次提交**" as well as "累计 **79** 次提交": the emphasis marks may wrap either
    # the digits alone or the whole phrase, so the pattern must tolerate both shapes.
    # A "N+" form is a LOWER BOUND and is compared as such: the decision package must not carry an
    # exact commit count, because every commit would then require editing the user's decision basis.
    # The exact count lives in the acceptance report, which has its own freshness check.
    foreach ($match in [regex]::Matches($package, '累计[^0-9]{0,12}(\d+)(\+?)\s*次提交')) {
        $stated = [int]$match.Groups[1].Value
        $isLowerBound = $match.Groups[2].Value -eq '+'
        if ($isLowerBound) {
            if ($commitCount -lt $stated) {
                $problems += ('decision package promises at least ' + $stated + ' session commits but there are only ' + $commitCount)
            }
        } elseif ($stated -ne $commitCount) {
            $problems += ('decision package states ' + $stated + ' session commits but this session has ' + $commitCount)
        }
    }
}

# --- gate step count --------------------------------------------------------------------
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$gateSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count
# The package writes "门禁 **43 步**全绿" (emphasis around the whole phrase) as well as
# "门禁 **43** 步"; tolerate both shapes, otherwise the gate-step comparison silently never matches.
foreach ($match in [regex]::Matches($package, '门禁\s*\*\*?(\d+)\s*步')) {
    $stated = [int]$match.Groups[1].Value
    if ($stated -ne $gateSteps) {
        $problems += ('decision package states ' + $stated + ' gate steps but the gate source defines ' + $gateSteps)
    }
}

# --- heading uniqueness ------------------------------------------------------------------
$headings = @([regex]::Matches($package, '(?m)^##\s+(\d+)\.') | ForEach-Object { $_.Groups[1].Value })
$duplicates = @($headings | Group-Object | Where-Object { $_.Count -gt 1 } | ForEach-Object { $_.Name })
foreach ($number in $duplicates) {
    $problems += ('decision package repeats the section number ' + $number)
}

Write-Host ('decision package freshness check: tests=' + $javaTotal + ', commits=' + $commitCount + ', gate steps=' + $gateSteps)
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stale statement(s) in the decision package')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update docs/评审记录/待裁定事项-2026-12-09.md so its stated facts match the current code.'
    exit 1
}
Write-Host 'OK: the decision package states current numbers'
exit 0
