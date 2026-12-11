param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# backup-workbuddy-memory.ps1 - keep a timestamped copy of the working-buddy session memory (2026-12-11)
#
# Purpose: .workbuddy/memory/ holds the working-buddy session memory (dated notes plus MEMORY.md). The directory is
#   listed in .gitignore (line 11) on purpose: those notes contain session transcripts and may mention tokens or
#   internal addresses, so they must never reach the public repository (the public-repository sensitive-info check is
#   a hard red line). The consequence is that git cannot restore them -- and on 2026-12-11 a recursive delete removed
#   four of those files (2026-12-01.md, 2026-12-04.md, 2026-12-2.md, MEMORY.md) with no git copy and no other
#   workspace holding the same project's notes, so they could not be recovered.
#
#   This script therefore keeps a local-only snapshot next to the source (still inside the ignored tree, so it can
#   never be committed by accident) and rotates old snapshots. The backup is a plain file copy: it needs no tooling and
#   no network, and it is intentionally NOT part of the gate (a local backup must not fail the build).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/backup-workbuddy-memory.ps1
#        powershell -NoProfile -ExecutionPolicy Bypass -File scripts/backup-workbuddy-memory.ps1 -DryRun
# Output: the snapshot path and the file count; exit 0 = snapshot written (or would be written with -DryRun).

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$source = Join-Path $root '.workbuddy\memory'
$backupRoot = Join-Path $root '.workbuddy\memory-backups'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$target = Join-Path $backupRoot $stamp
$keep = 10

if (-not (Test-Path -LiteralPath $source -PathType Container)) {
    Write-Host ('workbuddy memory not found: ' + $source)
    Write-Host 'Nothing to back up (the directory is created by the working-buddy plugin).'
    exit 0
}

$files = @(Get-ChildItem $source -File -ErrorAction SilentlyContinue)
if ($files.Count -eq 0) {
    Write-Host ('no memory files to back up in ' + $source)
    exit 0
}

if ($DryRun) {
    Write-Host ('DRY RUN: would copy ' + $files.Count + ' file(s) to ' + $target)
    foreach ($file in $files) { Write-Host ('  - ' + $file.Name + ' (' + $file.Length + ' B)') }
    exit 0
}

New-Item -ItemType Directory -Path $target -Force | Out-Null
foreach ($file in $files) {
    Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $target $file.Name) -Force
}
Write-Host ('workbuddy memory snapshot: ' + $files.Count + ' file(s) -> ' + $target)

# Rotate: keep the newest $keep snapshots, drop the rest.
$snapshots = @(Get-ChildItem $backupRoot -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending)
if ($snapshots.Count -gt $keep) {
    foreach ($old in $snapshots[$keep..($snapshots.Count - 1)]) {
        Remove-Item -LiteralPath $old.FullName -Recurse -Force
        Write-Host ('  removed old snapshot: ' + $old.Name)
    }
}
Write-Host ('snapshots kept: ' + @(Get-ChildItem $backupRoot -Directory -ErrorAction SilentlyContinue).Count + ' (limit ' + $keep + ')')
exit 0
