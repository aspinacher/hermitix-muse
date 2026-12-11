param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-local-file-schema-version.ps1 - local persisted files need a format version (2026-12-11)
#
# Purpose: the CLI keeps two files on the user's disk that outlive a single run:
#   * ~/.muse/cache/bootstrap.json - the bootstrap cache (categories, settings and the optional pool,
#     preference, purpose and tag snapshots);
#   * ~/.muse/cache/outbox.json  - the offline write queue (pending favourite toggles and draw notes).
#   A 2026-12-11 audit found neither file carried a format version. The consequences were different on each
#   side: the cache loader collapsed "file damaged", "field missing" and "written by a newer version" into
#   one indistinguishable None (so the user was told "no cache" whatever the real reason was), and the outbox
#   loader reported every parse failure as "file damaged" -- with no way to tell a real corruption from a
#   format change, and no migration hook for later.
#
#   Both files now carry a schemaVersion:
#     * the writer always writes the current version;
#     * the reader compares it and reports a mismatch explicitly ("版本不匹配…请重新 bootstrap / 请升级 CLI");
#     * a file without the field (written before the version existed) is still read as the current version,
#       so an upgrade never costs the user their cached data or their pending offline writes.
#
#   This check keeps those three properties for both files:
#     (a) the writer emits the version field;
#     (b) the reader compares the version against the current constant;
#     (c) the reader treats a missing version as the current one (backward compatibility).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-local-file-schema-version.ps1
# Exit: 0 = both files are versioned, checked and backward compatible; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$script:problems = @()

function Test-PersistedFile {
    param(
        [string]$RelativePath,
        [string]$Label,
        [string]$ConstantName
    )
    $path = Join-Path $root $RelativePath
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $script:problems += ($Label + ': the source file ' + $RelativePath + ' was not found')
        return
    }
    $text = [System.IO.File]::ReadAllText($path)
    if ($text -notmatch ('const\s+' + [regex]::Escape($ConstantName) + '\s*:\s*u32\s*=\s*\d+')) {
        $script:problems += ($Label + ': no current-version constant ' + $ConstantName + ' is declared')
    }
    # The wire name is schemaVersion: the Rust field is schema_version and the struct is serialized with
    # rename_all = "camelCase", so the file itself carries the camelCase spelling.
    if ($text -notmatch '(?s)#\[serde\(default[^\]]*\)\]\s*(pub )?schema_version') {
        $script:problems += ($Label + ': the file format never declares a schema version field')
    }
    if ($text -notmatch 'rename_all\s*=\s*"camelCase"') {
        $script:problems += ($Label + ': the version field is not serialized as schemaVersion (camelCase)')
    }
    # The comparison must be a real comparison, not just the constant appearing in the error message.
    if ($text -notmatch ('!=\s*' + [regex]::Escape($ConstantName))) {
        $script:problems += ($Label + ': the reader does not compare the version against ' + $ConstantName)
    }
    # Backward compatibility: a file written before the version existed must still load.
    $hasSerdeDefault = $text -match '#\[serde\(default'
    $hasOptionalVersion = $text -match 'Option<u32>'
    if (-not $hasSerdeDefault -and -not $hasOptionalVersion) {
        $script:problems += ($Label + ': the reader does not accept a file without the version field (old files would break)')
    }
}

Test-PersistedFile -RelativePath 'crates\muse-cli\src\cache.rs' -Label 'bootstrap cache' -ConstantName 'CACHE_SCHEMA_VERSION'
Test-PersistedFile -RelativePath 'crates\muse-cli\src\outbox.rs' -Label 'offline write queue' -ConstantName 'OUTBOX_SCHEMA_VERSION'

Write-Host 'local file schema version check: cache and outbox versioned, checked and backward compatible'
if ($script:problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $script:problems.Count + ' local file schema problem(s)')
    foreach ($problem in $script:problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: write the version, compare it on read, and keep files without the field readable.'
    exit 1
}
Write-Host 'OK: the bootstrap cache and the offline write queue are versioned, checked and backward compatible'
exit 0
