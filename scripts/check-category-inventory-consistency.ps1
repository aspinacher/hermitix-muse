param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-category-inventory-consistency.ps1 - the 12 category ids must agree everywhere (2026-12-10)
#
# Purpose: the category inventory crosses four layers and nothing checked it end to end:
#   * the authoritative source is the DATABASE (muse_category, seeded by the Flyway migrations), and
#     the desktop client intentionally has no static list (it reads /api/muse/bootstrap);
#   * the OpenAPI contract deliberately does NOT hard-code an enum -- it says the values come from
#     /api/muse/bootstrap. That wording is load-bearing: if it is dropped, consumers start guessing
#     category ids and a later contract edit could freeze a stale list into the contract.
#   * README lists the categories by their Chinese display names, the evaluation plan says "12",
#     and the data card said nothing at all.
#   A category renamed, added or removed in a migration would therefore silently desynchronise the
#   public documents from the database.
#
# This check pins the inventory with an explicit id -> Chinese-name baseline and requires:
#   1. the migration-seeded category ids equal the baseline set (no extra, none missing);
#   2. README lists exactly the baseline Chinese names, in the baseline order;
#   3. the evaluation plan and the data card both state the category count;
#   4. the OpenAPI contract still says the category values come from /api/muse/bootstrap.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-category-inventory-consistency.ps1
# Exit: 0 = the category inventory agrees across layers; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

# The baseline: category id -> Chinese display name, in the order the inventory is presented.
# These are the 12 USER-VISIBLE categories (bootstrap returns exactly these).
$baseline = [ordered]@{
    'character' = '虚构人物'
    'historical-figure' = '历史名人'
    'weapon' = '武器'
    'prop' = '道具'
    'plant' = '植物'
    'animal' = '动物'
    'clothing' = '服装'
    'attraction' = '旅游景点'
    'landmark' = '名胜古迹'
    'world' = '虚构世界'
    'faction' = '势力组织'
    'event' = '情节事件'
}
# Sentinel categories: the database also seeds two fallback categories for unknown-category input.
# They are NOT user-visible (bootstrap's categories list has 12 entries) but they DO take part in the
# archive-field definitions (14 x 7 fields = 98), which is why the counts in the documents differ.
$sentinels = @('fiction-default', 'real-default')
$problems = @()

# 1. The migration-seeded category ids must equal the baseline set.
$migrationDir = Join-Path $root 'server\src\main\resources\db\migration'
$seeded = New-Object System.Collections.Generic.HashSet[string]
foreach ($file in (Get-ChildItem -LiteralPath $migrationDir -File -Filter '*.sql')) {
    $sql = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($sql, "\('([a-z][a-z-]*)',\s*'(?:appearance|personality|background|abilities|habits|relations|current_status)'")) {
        $seeded.Add($match.Groups[1].Value) | Out-Null
    }
    foreach ($match in [regex]::Matches($sql, "INSERT INTO muse_category\s*\([^)]*\)\s*VALUES\s*\n?\s*\('([a-z][a-z-]*)'")) {
        $seeded.Add($match.Groups[1].Value) | Out-Null
    }
}
foreach ($id in $baseline.Keys) {
    if (-not $seeded.Contains($id)) { $problems += ('migration does not seed the baseline category: ' + $id) }
}
foreach ($id in $seeded) {
    if (-not $baseline.Contains($id) -and $sentinels -notcontains $id) {
        $problems += ('migration seeds a category that is neither a baseline category nor a known sentinel: ' + $id)
    }
}
foreach ($id in $sentinels) {
    if (-not $seeded.Contains($id)) { $problems += ('migration does not seed the sentinel category: ' + $id) }
}
if ($seeded.Count -ne ($baseline.Count + $sentinels.Count)) {
    $problems += ('migration seeds ' + $seeded.Count + ' categories but the baseline has ' + $baseline.Count + ' user categories + ' + $sentinels.Count + ' sentinels')
}

# 2. README must list exactly the baseline Chinese names, in order.
$readme = [System.IO.File]::ReadAllText((Join-Path $root 'README.md'))
$readmeMatch = [regex]::Match($readme, '12 个素材分类[^：]*：([^。]+)。')
if (-not $readmeMatch.Success) {
    $problems += 'README does not list the category inventory in the expected sentence'
} else {
    $listed = @($readmeMatch.Groups[1].Value -split '、' | ForEach-Object { $_.Trim() })
    $expected = @($baseline.Values)
    if ($listed.Count -ne $expected.Count) {
        $problems += ('README lists ' + $listed.Count + ' category names but the baseline has ' + $expected.Count)
    } else {
        for ($i = 0; $i -lt $expected.Count; $i++) {
            if ($listed[$i] -ne $expected[$i]) {
                $problems += ('README category #' + ($i + 1) + ' is "' + $listed[$i] + '" but the baseline says "' + $expected[$i] + '"')
            }
        }
    }
}

# 3. The evaluation plan and the data card must both state the category count.
foreach ($relative in @('docs\需求文档\评估计划.md', 'docs\数据资料\数据卡.md')) {
    $path = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $problems += ('required document missing: ' + $relative); continue }
    $text = [System.IO.File]::ReadAllText($path)
    if (-not [regex]::IsMatch($text, '12\s*个分类|12\s*类|12\s*个素材分类')) {
        $problems += ($relative + ' does not state the category count (12)')
    }
}

# 4. The contract must keep saying that category values come from bootstrap (not a frozen enum).
$contract = [System.IO.File]::ReadAllText((Join-Path $root 'contracts\muse-openapi.yaml'))
if (-not $contract.Contains('取值以 /api/muse/bootstrap 为准')) {
    $problems += 'OpenAPI contract no longer says that category values come from /api/muse/bootstrap'
}

Write-Host ('category inventory consistency check: ' + $baseline.Count + ' baseline categories, ' + $seeded.Count + ' seeded in migrations')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' category inventory mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: change the migration seed first, then update the baseline, README, evaluation plan and data card together.'
    exit 1
}
Write-Host 'OK: the category inventory agrees across migrations, README, evaluation plan, data card and the contract'
exit 0
