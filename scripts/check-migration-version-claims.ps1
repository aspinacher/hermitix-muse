param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-migration-version-claims.ps1 - documented migration ranges must match the real migrations (2026-12-11)
#
# Purpose: the requirement documents state the migration range that defines the data layer ("V1~V15",
#   "V1~V14+"). On 2026-12-11 both statements were stale: the newest migration was V16 (archive field
#   max length), while the requirement detail said V1~V15 and the SRS parent said V1~V14+. A reader
#   checking the data layer against the document would find two migrations the document never mentioned.
#
#   IMPORTANT (measured, not assumed): the newest migration must be found by NUMERIC version order.
#   Sorting the file names as strings puts "V10__" before "V9__", so a plain name sort reports V9 as the
#   newest migration -- exactly the wrong answer that briefly misled the audit.
#
#   Range forms handled:
#     * one span          V1~V16        -> the stated upper bound must be the newest migration;
#     * one span, Chinese V1 至 V16      -> same rule;
#     * segmented range   V1 至 V9、V11 至 V16 (V10 is a deliberately reserved slot)
#       -> the HIGHEST version mentioned must be the newest migration, and the FIRST half is not a
#          range on its own (it is followed by a comma and another segment), so it is skipped.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-migration-version-claims.ps1
# Exit: 0 = every stated migration range equals the real newest migration; 1 = N stale claims listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$migrationDir = Join-Path $root 'server\src\main\resources\db\migration'
if (-not (Test-Path -LiteralPath $migrationDir -PathType Container)) { throw 'migration directory missing' }

$versions = @()
foreach ($file in (Get-ChildItem -LiteralPath $migrationDir -File -Filter 'V*.sql')) {
    if ($file.Name -match '^V(\d+)') { $versions += [int]$Matches[1] }
}
if ($versions.Count -eq 0) { Write-Host 'no migrations found'; exit 0 }
$newest = ($versions | Sort-Object -Descending | Select-Object -First 1)

$documents = @(
    'docs\需求文档\需求文档-2026-12-05.md',
    'docs\需求文档\需求描述明细-2026-12-07.md',
    'docs\需求文档\评估计划.md',
    'docs\评审记录\阶段门评审.md',
    'docs\交付成果\发布运行手册.md',
    'docs\方案文档\数据库迁移序列-默认值登记卷.md'
)
$problems = @()
$checked = 0
foreach ($relative in $documents) {
    $path = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
    $text = [System.IO.File]::ReadAllText($path)

    # Segmented range: the highest version mentioned must be the newest migration.
    foreach ($match in [regex]::Matches($text, 'V1\s*至\s*V?(\d+)、V(\d+)\s*至\s*V?(\d+)')) {
        $checked++
        $highest = [int]$match.Groups[3].Value
        if ($highest -ne $newest) {
            $problems += ($relative + ' states the segmented migration range "' + $match.Value.Trim() + '" but its highest version is not the newest migration V' + $newest)
        }
    }

    # Single span: the stated upper bound must be the newest migration. A span immediately followed by a
    # comma is the first half of a segmented range, so it is not a statement on its own.
    foreach ($match in [regex]::Matches($text, 'V1\s*(?:[~～]|至)\s*V?(\d+)')) {
        $tail = $text.Substring($match.Index + $match.Length)
        if ($tail -match '^\s*、') { continue }
        $checked++
        $stated = [int]$match.Groups[1].Value
        if ($stated -ne $newest) {
            $problems += ($relative + ' states the migration range "' + $match.Value.Trim() + '" but the newest migration is V' + $newest)
        }
    }
}

Write-Host ('migration version claims check: newest migration is V' + $newest + ', ' + $checked + ' claim(s) compared in ' + $documents.Count + ' document(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' stale migration-version claim(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: update the statement to the current migration range (or add the missing migration).'
    exit 1
}
Write-Host 'OK: every documented migration range matches the real migrations'
exit 0
