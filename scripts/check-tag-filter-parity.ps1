param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-tag-filter-parity.ps1 - the client and the server must de-duplicate tag filters the same way (2026-12-12)
#
# Purpose: the desktop tag filter (ui_shell::parse_tag_filter) and the server (MuseTagAdmin.resolveTagFilterGroups)
#   both split on separators, trim and de-duplicate, but the client used to de-duplicate case-sensitively while the
#   server de-duplicates case-insensitively (seen.add(name.toLowerCase(Locale.ROOT))). Two spellings of one tag
#   therefore reached the server, the server silently dropped one, and the server's "最多 N 个标签" limit counted the
#   duplicate the client had kept -- the user could be refused for a tag they only entered once.
#
#   This check keeps the two ends aligned by comparing the de-duplication rule in the source of each side:
#     * the server must de-duplicate case-insensitively (toLowerCase inside the seen-set insertion);
#     * the client must do the same (to_lowercase when building its seen set);
#     * and the client must keep a unit test for that behaviour, so the rule cannot silently drift again.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-tag-filter-parity.ps1
# Exit: 0 = both ends de-duplicate the same way and the client has a test; 1 = N disagreements listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\service\MuseTagAdmin.java'
$clientPath = Join-Path $root 'apps\desktop\src\ui_shell.rs'
if (-not (Test-Path -LiteralPath $serverPath -PathType Leaf)) { Write-Host 'FAILED: MuseTagAdmin.java is missing'; exit 1 }
if (-not (Test-Path -LiteralPath $clientPath -PathType Leaf)) { Write-Host 'FAILED: the desktop ui_shell.rs is missing'; exit 1 }

$server = [System.IO.File]::ReadAllText($serverPath)
$client = [System.IO.File]::ReadAllText($clientPath)
# The CLI is a client as well: its draw --tags channel parses tags with the same rule. Its sources are kept
# separate so the CLI rule is judged on its own: the desktop client also calls to_lowercase, which would otherwise
# mask a CLI that stopped de-duplicating case-insensitively.
$cliText = ''
foreach ($cliFile in (Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter '*.rs')) {
    $cliText += "`n" + [System.IO.File]::ReadAllText($cliFile.FullName)
}

# The server de-duplicates case-insensitively (the seen set stores the lower-cased name).
if ($server -notmatch 'seen\.add\(name\.toLowerCase\(Locale\.ROOT\)\)') {
    $problems += 'the server no longer de-duplicates tag filter names case-insensitively (MuseTagAdmin.resolveTagFilterGroups)'
}
# The client must build its seen set from the lower-cased name as well.
if ($client -notmatch 'tag\.to_lowercase\(\)') {
    $problems += 'the desktop client no longer de-duplicates tag filter names case-insensitively (ui_shell::parse_tag_filter)'
}
# The rule must be covered by a client-side test so it cannot drift again.
if ($client -notmatch 'deduplicates_case_insensitively_like_the_server') {
    $problems += 'the desktop client has no unit test for the case-insensitive de-duplication rule'
}

# The CLI is a client too: its --tags channel must use the same case-insensitive de-duplication rule.
if (-not $cliText.Contains('parse_draw_tags') -or $cliText -notmatch 'tag\.to_lowercase\(\)') {
    $problems += 'the CLI draw --tags channel no longer de-duplicates case-insensitively (commands.rs::parse_draw_tags)'
}
if ($cliText -notmatch 'legacy_tags_deduplicate_case_insensitively_like_the_server') {
    $problems += 'the CLI has no unit test for the case-insensitive de-duplication rule'
}

Write-Host 'tag filter parity check: desktop client, CLI and server de-duplication rules compared'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' tag filter parity problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the client de-duplication identical to the server and keep its unit test.'
    exit 1
}
Write-Host 'OK: the client and the server de-duplicate tag filter names the same way, and the rule has a test'
exit 0
