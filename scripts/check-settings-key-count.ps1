# check-settings-key-count.ps1 - the bootstrap settings key count must agree everywhere it is asserted (2026-12-09)
#
# Purpose: the expected bootstrap settings key count is asserted in THREE places -- two server unit
#   tests and the end-to-end script. When a migration adds a setting key, all three must move
#   together; forgetting one breaks the release chain at the E2E step (this happened: V16 added
#   material.archive.field.max.length, the unit tests were updated to 37 but e2e-muse.ps1 kept 36,
#   so the release dry-run died at gate:e2e-muse). This check makes the three copies comparable so
#   they cannot silently drift apart.
#
# Note: the exact count cannot be derived from the migration SQL alone, because V15 removes settings
#   with a wildcard (`DELETE FROM muse_setting WHERE setting_key LIKE 'combo.%'`). The runtime check
#   lives in e2e-muse.ps1 (it compares the live bootstrap against the expected count); this script
#   guards the *consistency* of the duplicated constant.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-settings-key-count.ps1
# Exit: 0 = all asserted copies agree; 1 = N copies disagree (values listed).

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$javaFiles = @(
    (Join-Path $root 'server\src\test\java\com\hermitix\muse\service\MuseRuntimeCatalogTest.java'),
    (Join-Path $root 'server\src\test\java\com\hermitix\muse\service\TagTest.java')
)
$e2ePath = Join-Path $root 'scripts\e2e-muse.ps1'

$copies = @()
foreach ($path in $javaFiles) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        Write-Host ('FAILED: 文件不存在 ' + $path)
        exit 1
    }
    $text = [System.IO.File]::ReadAllText($path)
    $match = [regex]::Match($text, 'assertEquals\((\d+),\s*(?:snapshot|settings)\.size\(\)')
    if (-not $match.Success) {
        Write-Host ('FAILED: 在 ' + (Split-Path -Leaf $path) + ' 里找不到 settings 键数断言')
        exit 1
    }
    $copies += [pscustomobject]@{ Where = (Split-Path -Leaf $path); Value = [int]$match.Groups[1].Value }
}

if (-not (Test-Path -LiteralPath $e2ePath -PathType Leaf)) {
    Write-Host ('FAILED: 文件不存在 ' + $e2ePath)
    exit 1
}
$e2eText = [System.IO.File]::ReadAllText($e2ePath)
$e2eMatch = [regex]::Match($e2eText, '\$expectedSettingsKeys\s*=\s*(\d+)')
if (-not $e2eMatch.Success) {
    Write-Host 'FAILED: 在 scripts/e2e-muse.ps1 里找不到 $expectedSettingsKeys 断言'
    exit 1
}
$copies += [pscustomobject]@{ Where = 'e2e-muse.ps1'; Value = [int]$e2eMatch.Groups[1].Value }

$distinct = @($copies | Select-Object -ExpandProperty Value | Sort-Object -Unique)
Write-Host ('settings key count check: ' + $copies.Count + ' asserted copy/copies found')
foreach ($copy in $copies) {
    Write-Host ('  - ' + $copy.Where + ': ' + $copy.Value)
}

if ($distinct.Count -ne 1) {
    Write-Host ('FAILED: the asserted settings key count disagrees (' + ($distinct -join ' vs ') + ')')
    Write-Host 'A migration added or removed a setting key: update every copy in the same change.'
    exit 1
}
Write-Host ('OK: every copy asserts ' + $distinct[0] + ' settings keys')
exit 0
