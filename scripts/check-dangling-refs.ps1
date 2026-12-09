# check-dangling-refs.ps1 - find document references that point to missing files (2026-12-09)
#
# Purpose: rule 22 requires no dangling references. A reference is a backticked path that
#   starts with docs/ and ends with .md. Earlier checks only scanned live docs; the archive
#   area had 26 unresolved references (historical, from files that were later archived or
#   deleted) that nobody could see. This check reports them with a non-zero exit so the
#   debt is measurable and can be paid down incrementally.
#
# Usage: pwsh -File scripts/check-dangling-refs.ps1
#   -Scope live     (default) only docs/ outside archive and split-volume dirs -> must be 0
#   -Scope archive  every docs/**/*.md EXCEPT split-volume dirs -> reports archive debt
#   -Scope all      includes split-volume dirs. Split volumes are HISTORICAL SNAPSHOTS of the
#                   original text (kept byte-identical so zero-loss stays verifiable), so their
#                   backticked paths point at files that existed WHEN they were written and
#                   may be gone now. Those are history, not broken links: do NOT edit them.
#                   Use -Scope archive for links that must resolve today.
# Exit: 0 = no dangling references in scope; 1 = N dangling references listed.
#
# Note: placeholders such as docs/<历史稿>.md are skipped (they are examples, not links).

param(
    [ValidateSet('live', 'archive', 'all')]
    [string]$Scope = 'live'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$docsRoot = Join-Path $root 'docs'
if (-not (Test-Path -LiteralPath $docsRoot -PathType Container)) { throw 'docs dir missing' }

$files = Get-ChildItem -LiteralPath $docsRoot -Recurse -File -Filter '*.md'
if ($Scope -ne 'all') {
    $files = $files | Where-Object { $_.FullName -notmatch '[\\/]归档[\\/]' -and $_.FullName -notmatch '-分卷[\\/]' }
}

$refs = @{}
foreach ($file in $files) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($line in ($text -split "`n")) {
        foreach ($match in [regex]::Matches($line, '`(docs/[^`*]+\.md)`')) {
            $path = $match.Groups[1].Value
            if ($path.Contains('<')) { continue }
            if (-not $refs.ContainsKey($path)) { $refs[$path] = @() }
            $refs[$path] += ,@($file.FullName.Replace($root + '\', ''))
        }
    }
}

$missing = @()
foreach ($path in ($refs.Keys | Sort-Object)) {
    $full = Join-Path $root ($path -replace '/', '\')
    if (-not (Test-Path -LiteralPath $full)) { $missing += $path }
}

if ($missing.Count -gt 0) {
    Write-Host ('dangling doc references (' + $Scope + ' scope): ' + $missing.Count)
    foreach ($path in $missing) { Write-Host ('  - ' + $path) }
    exit 1
}

Write-Host ('dangling doc references OK (' + $Scope + ' scope): ' + $refs.Count + ' reference(s) resolved')
exit 0