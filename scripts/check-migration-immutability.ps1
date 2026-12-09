Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-migration-immutability.ps1 - migrations that shipped in a released tag must never change (2026-12-10)
#
# Purpose: Flyway records a checksum per applied migration and REFUSES to start when a migration file
#   changed after it was applied. That failure surfaced during the remote deploy test on dev01:
#   "Migration checksum mismatch for migration version 15" -- an environment had applied an earlier
#   version of V15 (still unreleased, so editing it was legitimate) and then could not start the new
#   jar. For migrations that ALREADY SHIPPED in a release tag, editing them is simply wrong: every
#   deployed database would refuse to start.
#
# Rule enforced: every migration file present in the newest released tag must be byte-identical in
#   the index (i.e. exactly what would be committed). The newest tag becomes v0.4.0 after the release,
#   so V13..V16 are frozen automatically -- the check evolves with the releases instead of needing a
#   manual baseline.
#
# Note: the first statement is intentionally NOT a comment -- some file-editing helpers strip a
#   leading '#' from the first line, which would break the script with a confusing parse error.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-migration-immutability.ps1
# Exit: 0 = all released migrations are unchanged (or the repo has no release tag yet); 1 = N changed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$migrationDir = 'server/src/main/resources/db/migration'

$tags = @(& git -c ("safe.directory=" + $root) -C $root tag --sort=-v:refname)
if ($LASTEXITCODE -ne 0) { throw 'git tag failed' }
if ($tags.Count -eq 0) {
    Write-Host 'migration immutability check: no release tag yet, nothing to compare'
    exit 0
}
$releasedTag = $tags[0].Trim()

# -r is required: without it ls-tree returns the DIRECTORY entry, and hash-object cannot hash a directory.
$released = @(& git -c ("safe.directory=" + $root) -C $root ls-tree -r --name-only $releasedTag -- ($migrationDir + '/'))
if ($LASTEXITCODE -ne 0) { throw ('git ls-tree failed for tag ' + $releasedTag) }
if ($released.Count -eq 0) {
    Write-Host ('migration immutability check: tag ' + $releasedTag + ' has no migrations, nothing to compare')
    exit 0
}

$changed = @()
foreach ($path in $released) {
    $oldHash = (& git -c ("safe.directory=" + $root) -C $root rev-parse ("{0}:{1}" -f $releasedTag, $path)).Trim()
    if ($LASTEXITCODE -ne 0) { throw ('git rev-parse failed for ' + $path) }
    # Compare against the INDEX blob, not the raw file bytes: git applies clean filters (line-ending
    # conversion) when a file is staged, so hashing the working-tree bytes would report a false
    # difference for every file with CRLF working copies. The index blob is exactly what would be
    # committed, which is the thing that must not change.
    $indexLine = (& git -c ("safe.directory=" + $root) -C $root ls-files -s -- $path)
    if ($LASTEXITCODE -ne 0 -or -not $indexLine) { throw ('git ls-files -s failed for ' + $path) }
    $newHash = (($indexLine -split '\s+')[1]).Trim()
    if ($oldHash -ne $newHash) { $changed += (Split-Path -Leaf $path) }
}

Write-Host ('migration immutability check: ' + $released.Count + ' released migration(s) compared against tag ' + $releasedTag)
if ($changed.Count -gt 0) {
    Write-Host ('FAILED: ' + $changed.Count + ' migration(s) shipped in ' + $releasedTag + ' were modified afterwards:')
    foreach ($name in $changed) {
        Write-Host ('  - ' + $name + ' (Flyway checksums differ => every deployed database refuses to start)')
    }
    Write-Host 'Fix: revert the migration to its released content. If the change is genuinely needed, add a NEW migration instead.'
    exit 1
}
Write-Host ('OK: every migration shipped in ' + $releasedTag + ' is byte-identical')
exit 0
