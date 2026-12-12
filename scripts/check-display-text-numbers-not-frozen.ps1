param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-display-text-numbers-not-frozen.ps1 - display text must not freeze limit numbers (2026-12-12)
#
# Purpose: step 89 guards the server: a limit-stating error message must build its number from a variable. This step is the
#   client-display mirror: a user-visible text that cites a limit or a truncation count ("日志仅展示前 10 条",
#   "描述 20～2000 字，标签最多 8 个", "每页 20 条") must interpolate the number from a setting or a named constant.
#   A static string with the digits baked in lies to the user the moment an operator changes the database: the limit
#   changes, the label keeps promising the old number. The real instance fixed in batch 118: the import-error log said
#   "前 10 条" while the code took 10 from a constant -- changing one without the other was one edit away.
#
#   Scope: the desktop app (apps/desktop/src) and the CLI (crates/muse-cli/src) -- the two surfaces that render text.
#   Test modules are excluded: fixture assertions legitimately contain concrete numbers (they pin rendered output).
#   Comments are stripped before scanning: a comment may discuss a number without displaying it.
#
#   Patterns checked (each is a citation of a limit or truncation in display text):
#     * 展示前\s*\d+\s*条          -- truncation count citation
#     * 描述\s*\d+\s*～\s*\d+\s*字 -- min～max length citation
#     * 标签最多\s*\d+\s*个        -- count-limit citation
#     * 每页\s*\d+\s*条            -- page-size citation
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-display-text-numbers-not-frozen.ps1
# Exit: 0 = no display text freezes a limit number; 1 = N frozen citations listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$patterns = @(
    @{ Pattern = '展示前\s*\d+\s*条'; Label = 'truncation count' },
    @{ Pattern = '描述\s*\d+\s*～\s*\d+\s*字'; Label = 'min-max length' },
    @{ Pattern = '标签最多\s*\d+\s*个'; Label = 'count limit' },
    @{ Pattern = '每页\s*\d+\s*条'; Label = 'page size' }
)

$targets = @(
    (Join-Path $root 'apps\desktop\src'),
    (Join-Path $root 'crates\muse-cli\src')
)
$scanned = 0
foreach ($dir in $targets) {
    if (-not (Test-Path -LiteralPath $dir -PathType Container)) { continue }
    foreach ($file in (Get-ChildItem $dir -Recurse -File -Filter '*.rs')) {
        $text = [System.IO.File]::ReadAllText($file.FullName)
        # Tests legitimately pin concrete numbers in fixture assertions; everything from #[cfg(test)] on is out of scope.
        $cut = $text.IndexOf('#[cfg(test)]')
        if ($cut -ge 0) { $text = $text.Substring(0, $cut) }
        # Strip block comments, then line comments, so documentation cannot trip the patterns.
        $text = [regex]::Replace($text, '(?s)/\*.*?\*/', '')
        $text = [regex]::Replace($text, '(?m)//.*$', '')
        $scanned++
        $lines = $text -split "`n"
        for ($i = 0; $i -lt $lines.Length; $i++) {
            foreach ($entry in $patterns) {
                if ($lines[$i] -match $entry.Pattern) {
                    $problems += ($file.FullName.Substring($root.Length + 1) + ':' + ($i + 1) + ' freezes a ' + $entry.Label + ' in display text: ' + $lines[$i].Trim())
                }
            }
        }
    }
}
if ($scanned -eq 0) {
    $problems += 'no client source could be scanned (the target directories may have moved)'
}

Write-Host ('display text freeze check: ' + $scanned + ' file(s) scanned (desktop + CLI, test modules excluded)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' frozen display number(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: interpolate the number from the setting or the named constant instead of baking digits into the text.'
    exit 1
}
Write-Host 'OK: no display text freezes a limit or truncation number'
exit 0
