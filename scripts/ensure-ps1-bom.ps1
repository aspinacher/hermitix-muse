# ensure-ps1-bom.ps1 - ensure every PowerShell script with non-ASCII text carries a UTF-8 BOM (2026-12-09)
#
# Why this script exists (and why it is deliberately pure ASCII):
#   Windows PowerShell 5.1 decodes a BOM-less script with the system ANSI code page, so Chinese
#   text becomes garbled AND may break string literals, which breaks PARSING entirely.
#   Two separate incidents in one session:
#     1. scripts/release-muse.ps1 shipped without a BOM -> the release chain could not run at all.
#     2. The file edit helper rewrites a .ps1 WITHOUT preserving its BOM -> after any edit the
#        encoding silently regresses. The same trap applies to this script, so THIS script must be
#        able to run without a BOM => it is written in pure ASCII on purpose.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/ensure-ps1-bom.ps1
#   -Check   report only, exit 1 if any script would break (no writes)
# Exit: 0 = all scripts carry a BOM (or were fixed); 1 = -Check found a missing BOM.
#
# The operation is BYTE LEVEL on purpose: decoding and re-encoding would risk a double BOM.
# Rule 22 / the sibling check scripts/check-ps1-encoding.ps1 enforce the same rule on every gate run.

param(
    [switch]$Check
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$scriptRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '.'))
$bom = [byte[]](0xEF, 0xBB, 0xBF)

function Test-HasBom {
    param([byte[]]$Bytes)
    return ($Bytes.Length -ge 3 -and $Bytes[0] -eq 0xEF -and $Bytes[1] -eq 0xBB -and $Bytes[2] -eq 0xBF)
}

$fixed = @()
$missing = @()
foreach ($file in (Get-ChildItem -LiteralPath $scriptRoot -File -Filter '*.ps1' | Sort-Object Name)) {
    $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    $nonAscii = ([regex]::Matches($text, '[^\x00-\x7F]')).Count
    if ($nonAscii -eq 0) { continue }
    if (Test-HasBom -Bytes $bytes) { continue }
    if ($Check) {
        $missing += $file.Name
        continue
    }
    # Byte level: prepend the BOM without decoding/re-encoding the body.
    $combined = New-Object byte[] ($bytes.Length + 3)
    [Array]::Copy($bom, 0, $combined, 0, 3)
    [Array]::Copy($bytes, 0, $combined, 3, $bytes.Length)
    [System.IO.File]::WriteAllBytes($file.FullName, $combined)
    $fixed += $file.Name
}

if ($Check) {
    if ($missing.Count -gt 0) {
        Write-Host ('FAILED: ' + $missing.Count + ' script(s) with non-ASCII text lack a UTF-8 BOM:')
        foreach ($name in $missing) { Write-Host ('  - ' + $name) }
        exit 1
    }
    Write-Host 'OK: every script with non-ASCII text carries a UTF-8 BOM'
    exit 0
}

if ($fixed.Count -gt 0) {
    Write-Host ('added UTF-8 BOM to ' + $fixed.Count + ' script(s):')
    foreach ($name in $fixed) { Write-Host ('  - ' + $name) }
} else {
    Write-Host 'OK: nothing to fix (all scripts with non-ASCII text already carry a BOM)'
}
exit 0
