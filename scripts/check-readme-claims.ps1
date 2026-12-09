Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-readme-claims.ps1 - README links and referenced scripts must stay true (2026-12-10)
#
# Purpose: README is the FIRST document a new user reads (it is also what a fresh clone starts
#   from). It drifted twice without anyone noticing:
#     1. The handover link pointed at 开发交接.md, but the file is 开发交接-索引.md (plus volumes)
#        -> the very first link was dead.
#     2. The shell-completion line counts were hard-coded (bash 992 / zsh 522) while the actual
#        output had grown to 1314 / 692 after new commands were added.
#   A hand-maintained README cannot be trusted to match the tree, so this check makes the claims
#   verifiable: every relative link in README must resolve, every scripts/... path it mentions must
#   exist, and the environment-variable table must list the names the server actually reads.
#
# Note: the first statement is intentionally NOT a comment -- some file-editing helpers strip a
#   leading '#' from the first line, which would break the script with a confusing parse error.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-readme-claims.ps1
# Exit: 0 = every README claim checks out; 1 = N broken claims listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$readmePath = Join-Path $root 'README.md'
if (-not (Test-Path -LiteralPath $readmePath -PathType Leaf)) { throw 'README.md missing' }
$text = [System.IO.File]::ReadAllText($readmePath)

$problems = @()

# 1. Relative markdown links must resolve (external links are out of scope).
$linkCount = 0
foreach ($match in [regex]::Matches($text, '\[[^\]]+\]\(([^)#]+)(#[^)]*)?\)')) {
    $target = $match.Groups[1].Value
    if ($target -match '^(https?|mailto)') { continue }
    $linkCount++
    $resolved = Join-Path $root $target
    if (-not (Test-Path -LiteralPath $resolved)) {
        $problems += ('README link points to a missing path: ' + $target)
    }
}

# 2. Every scripts/... path mentioned in README must exist.
$scriptCount = 0
foreach ($match in [regex]::Matches($text, 'scripts[/\\][A-Za-z0-9_.-]+\.ps1')) {
    $scriptCount++
    $relative = $match.Value -replace '\\', '/'
    $resolved = Join-Path $root ($relative -replace '/', '\')
    if (-not (Test-Path -LiteralPath $resolved -PathType Leaf)) {
        $problems += ('README mentions a missing script: ' + $relative)
    }
}

# 3. The environment-variable table must cover the variables the server actually reads.
$serverEnv = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $source = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($source, 'MUSE_[A-Z_]+')) {
        $serverEnv += $match.Value
    }
}
$serverEnv = @($serverEnv | Sort-Object -Unique)
$missingEnv = @()
foreach ($name in $serverEnv) {
    if (-not $text.Contains($name)) { $missingEnv += $name }
}
foreach ($name in $missingEnv) {
    $problems += ('README does not document the server environment variable: ' + $name)
}

Write-Host ('readme claims check: ' + $linkCount + ' relative link(s), ' + $scriptCount + ' script path(s), ' + $serverEnv.Count + ' server env var(s) verified')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' README claim(s) do not match the tree')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: every README link, script path and environment variable checks out'
exit 0
