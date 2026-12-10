param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-architecture-numeric-claims.ps1 - architecture statements about endpoints and migrations must be true (2026-12-11)
#
# Purpose: a 2026-12-11 audit (two independent read-only sub-agents) compared docs/方案文档/技术架构.md and
#   the current plan document against the contract and the migration folder. Findings:
#     * the architecture note listed NO Muse endpoint paths at all (it only said "health endpoint"), while the
#       contract actually declares 18 path items and 30 operations;
#     * the migration folder holds 15 files with versions V1..V9 and V11..V16 -- V10 is a DELIBERATE reserved
#       slot (Flyway outOfOrder support, guarded by the server-side FlywayOutOfOrderTest), not a missing file;
#     * the plan document (the current baseline) states no endpoint/table/migration counts, so it needed no edit.
#   The architecture note now carries a dated review note with those facts, and this check keeps every such
#   statement true: a document may not claim N endpoints/paths/operations/migrations when the measured value
#   differs, and the newest migration version must match the migration folder.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-architecture-numeric-claims.ps1
# Exit: 0 = every such statement matches the contract and the migration folder; 1 = N stale statements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# --- measure the contract ----------------------------------------------------------------
$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'
if (-not (Test-Path -LiteralPath $contractPath -PathType Leaf)) { throw 'OpenAPI contract missing' }
$contractLines = [System.IO.File]::ReadAllLines($contractPath)
$pathItems = 0
$operations = 0
$inPaths = $false
foreach ($line in $contractLines) {
    if ($line -match '^paths:') { $inPaths = $true; continue }
    if ($inPaths -and $line -match '^\S') { break }
    if (-not $inPaths) { continue }
    if ($line -match '^  /') { $pathItems++ }
    elseif ($line -match '^    (get|post|put|delete|patch|head|options):') { $operations++ }
}

# --- measure the migrations ----------------------------------------------------------------
$migrationDir = Join-Path $root 'server\src\main\resources\db\migration'
$migrationFiles = @(Get-ChildItem -LiteralPath $migrationDir -File -Filter 'V*.sql')
$migrationCount = $migrationFiles.Count
$versions = @()
foreach ($file in $migrationFiles) {
    if ($file.Name -match '^V(\d+)') { $versions += [int]$Matches[1] }
}
$newestMigration = ($versions | Sort-Object -Descending | Select-Object -First 1)

$documents = @(
    'docs\方案文档\技术架构.md',
    'docs\方案文档\方案文档-2026-12-05.md',
    'docs\方案文档\数据库迁移序列-默认值登记卷.md',
    'docs\需求文档\评估计划.md',
    'docs\评审记录\阶段门评审.md'
)
$checked = 0
foreach ($relative in $documents) {
    $path = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
    $text = [System.IO.File]::ReadAllText($path)

    # endpoint / path / operation counts
    foreach ($match in [regex]::Matches($text, '(\d+)\s*个\s*(端点|路径项|路径)|(\d+)\s*个\s*操作')) {
        $value = 0
        foreach ($group in $match.Groups) { if ($group.Value -match '^(\d+)$') { $value = [int]$Matches[1]; break } }
        if ($value -le 0) { continue }
        $checked++
        $isOperation = $match.Value -match '操作'
        $expected = if ($isOperation) { $operations } else { $pathItems }
        if ($value -ne $expected) {
            $problems += ($relative + ' states "' + $match.Value.Trim() + '" but the contract declares ' + $pathItems + ' path items and ' + $operations + ' operations')
        }
    }

    # migration file count
    foreach ($match in [regex]::Matches($text, '迁移(?:目录)?(?:现有|共|有)?\s*\**(\d+)\s*个(?:文件|迁移)|(\d+)\s*个迁移文件')) {
        $value = 0
        foreach ($group in $match.Groups) { if ($group.Value -match '^(\d+)$') { $value = [int]$Matches[1]; break } }
        if ($value -le 0) { continue }
        $checked++
        if ($value -ne $migrationCount) {
            $problems += ($relative + ' states "' + $match.Value.Trim() + '" but the migration folder holds ' + $migrationCount + ' files')
        }
    }

    # newest migration version
    foreach ($match in [regex]::Matches($text, '最新迁移(?:版本)?(?:为|是|:|：)?\s*\**V(\d+)')) {
        $value = [int]$match.Groups[1].Value
        $checked++
        if ($value -ne $newestMigration) {
            $problems += ($relative + ' states the newest migration is V' + $value + ' but the migration folder newest is V' + $newestMigration)
        }
    }
}

Write-Host ('architecture numeric claims check: contract ' + $pathItems + ' path items / ' + $operations + ' operations, migrations ' + $migrationCount + ' files (newest V' + $newestMigration + '), ' + $checked + ' claim(s) compared')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stale numeric claim(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update the statement to the measured value.'
    exit 1
}
Write-Host 'OK: every architecture statement about endpoints and migrations matches the repository'
exit 0
