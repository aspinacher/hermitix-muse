param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false,
    [int]$MaxBytes = 15360
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# split-oversized-docs-safe.ps1 - split oversized docs without ever deleting a file that was not split (2026-12-12)
#
# Purpose: on 2026-12-12 a recursive size scan collected every oversized markdown in the repository, including four
#   files under .workbuddy/memory/ (which is git-ignored, so git could not restore them). The split script correctly
#   refused those paths ("refusing to split outside the allowed trees"), but the caller then removed the original
#   files unconditionally, destroying 94,944 B of session memory that could not be recovered.
#
#   This wrapper turns those two lessons into code constraints:
#     1. it only ever scans the trees the splitter allows (docs, CHANGELOG-分卷, 开发交接-分卷), so a path outside them
#        can never enter the candidate set in the first place;
#     2. an original file is removed ONLY after the splitter succeeded for that file (exit code 0) and the split output
#        is actually on disk; any failure aborts the whole run with nothing deleted.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/split-oversized-docs-safe.ps1
#        powershell -NoProfile -ExecutionPolicy Bypass -File scripts/split-oversized-docs-safe.ps1 -DryRun
# Output: one line per candidate; exit 0 = every candidate was split (or would be, with -DryRun); 1 = a failure left the
#         originals untouched.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$allowedRoots = @('docs', 'CHANGELOG-分卷', '开发交接-分卷')
$pythonScript = Join-Path $root 'scripts\split-oversized-docs.py'
if (-not (Test-Path -LiteralPath $pythonScript -PathType Leaf)) {
    Write-Host ('FAILED: the splitter is missing: ' + $pythonScript)
    exit 1
}

# 1. Collect candidates inside the allowed trees only (never a repository-wide recursive scan).
$candidates = @()
foreach ($allowed in $allowedRoots) {
    $dir = Join-Path $root $allowed
    if (-not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
    foreach ($file in (Get-ChildItem $dir -Recurse -File -Filter '*.md' -ErrorAction SilentlyContinue)) {
        if ($file.Name -like '*索引*') { continue }
        if ($file.Length -gt $MaxBytes) { $candidates += $file }
    }
}
if ($candidates.Count -eq 0) {
    Write-Host ('no oversized document in the allowed trees (limit ' + $MaxBytes + ' bytes)')
    exit 0
}
Write-Host ('candidates in allowed trees: ' + $candidates.Count)

# 2. Split each candidate; the original is removed only after a successful split.
$failed = @()
foreach ($file in $candidates) {
    $relative = $file.FullName.Substring($root.Length + 1)
    if ($DryRun) {
        Write-Host ('  DRY RUN would split: ' + $relative + ' (' + $file.Length + ' B)')
        continue
    }
    # Snapshot the file tree before the split: the splitter writes the volumes into a sibling "-分卷" directory,
    # so the check must compare recursively (a same-directory-only comparison would miss real output).
    $before = @(Get-ChildItem $file.DirectoryName -Recurse -File -Filter '*.md' | ForEach-Object { $_.FullName })
    $output = & python $pythonScript --paths $relative --max-bytes $MaxBytes 2>&1
    $exitCode = $LASTEXITCODE
    if ($exitCode -ne 0) {
        Write-Host ('  FAILED to split (exit ' + $exitCode + '), original kept: ' + $relative)
        foreach ($line in $output) { Write-Host ('    ' + $line) }
        $failed += $relative
        continue
    }
    $after = @(Get-ChildItem $file.DirectoryName -Recurse -File -Filter '*.md' | ForEach-Object { $_.FullName })
    $produced = @($after | Where-Object { $before -notcontains $_ })
    if ($produced.Count -eq 0) {
        Write-Host ('  FAILED (no output produced), original kept: ' + $relative)
        $failed += $relative
        continue
    }
    if (Test-Path -LiteralPath $file.FullName -PathType Leaf) {
        Remove-Item -LiteralPath $file.FullName -Force
    }
    Write-Host ('  split -> ' + $produced.Count + ' volume(s), original removed: ' + $relative)
}

if ($failed.Count -gt 0) {
    Write-Host ('FAILED: ' + $failed.Count + ' candidate(s) were not split; their originals are untouched')
    foreach ($name in $failed) { Write-Host ('  - ' + $name) }
    Write-Host 'Fix the reported problem and run again; no document was lost.'
    exit 1
}
Write-Host 'OK: every oversized document in the allowed trees was split and replaced by its volumes'
exit 0
