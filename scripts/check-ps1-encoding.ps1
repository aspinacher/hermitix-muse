# check-ps1-encoding.ps1 - PowerShell 5.1 scripts containing non-ASCII text must carry a UTF-8 BOM (2026-12-09)
#
# Purpose: Windows PowerShell 5.1 decodes a BOM-less script as the system ANSI code page, so any
#   Chinese text in it is garbled -- and the garbling can break string literals and therefore the
#   PARSE itself. This was found the hard way: scripts/release-muse.ps1 (995 non-ASCII chars) failed
#   to parse at all ("Unexpected token ')' in expression or statement"), i.e. the release script could
#   not run under PowerShell 5.1. The gate entry script scripts/run-gate.ps1 happened to survive only
#   because its non-ASCII text sits in comments.
#
# Rule: a .ps1 file that contains any non-ASCII character MUST start with the UTF-8 BOM
#   (EF BB BF). Pure-ASCII scripts are unaffected by ANSI decoding and are therefore not required to
#   carry a BOM -- the check stays precise instead of blanket-demanding one.
#
# Usage: pwsh -File scripts/check-ps1-encoding.ps1
# Exit: 0 = every non-ASCII script carries a BOM; 1 = N broken scripts listed.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$scriptRoot = Join-Path $root 'scripts'

$files = Get-ChildItem -LiteralPath $scriptRoot -File -Filter '*.ps1'
$problems = @()
$checked = 0
foreach ($file in $files) {
    $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
    $hasBom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    $nonAscii = ([regex]::Matches($text, '[^\x00-\x7F]')).Count
    if ($nonAscii -eq 0) { continue }
    $checked++
    if (-not $hasBom) {
        $problems += "$($file.Name) 含 $nonAscii 个非 ASCII 字符但**缺 UTF-8 BOM**（PowerShell 5.1 会按 ANSI 解码，可能破坏字符串字面量导致解析失败）"
    }
}

Write-Host ('ps1 encoding check: ' + $files.Count + ' script(s) scanned, ' + $checked + ' with non-ASCII text')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' script(s) would break under PowerShell 5.1')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: every script with non-ASCII text carries a UTF-8 BOM'
exit 0