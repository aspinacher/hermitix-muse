param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-cli-error-json-contract.ps1 - the CLI error JSON shape must match its documented contract (2026-12-11)
#
# Purpose: `musectl --output json` promises a machine-readable error object on stderr. The contract document
#   (docs/方案文档/重构治理规划-2026-12-09-机器可读契约.md) declares five fields:
#   code / message / traceId / suggestion / exitCode.
#   A 2026-12-11 audit found the main path matched, but the fallback used when JSON serialization failed
#   emitted only two fields (message / exitCode) -- so a script could receive an object with a different shape
#   than the one the contract documents. The fallback now emits the same five fields with null for the
#   ones it cannot provide.
#
#   This check keeps the three sides aligned:
#     (a) the fields the contract document declares;
#     (b) the fields the implementation's error_json writes on the normal path;
#     (c) the fields the fallback path writes (it must not degrade to a smaller object).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-cli-error-json-contract.ps1
# Exit: 0 = the documented and implemented error shapes agree; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$docPath = Join-Path $root 'docs\方案文档\重构治理规划-2026-12-09-机器可读契约.md'
if (-not (Test-Path -LiteralPath $docPath -PathType Leaf)) {
    $problems += 'the machine-readable contract document is missing'
} else {
    $docText = [System.IO.File]::ReadAllText($docPath)
    $declared = @()
    foreach ($name in @('code', 'message', 'traceId', 'suggestion', 'exitCode')) {
        if ($docText.Contains($name)) { $declared += $name }
    }
    if ($declared.Count -eq 0) {
        $problems += 'the contract document does not declare the CLI error JSON fields'
    } else {
        $mainFile = Get-ChildItem (Join-Path $root 'crates\muse-cli\src') -Recurse -File -Filter 'main.rs' | Select-Object -First 1
        if ($null -eq $mainFile) {
            $problems += 'the CLI main.rs was not found'
        } else {
            $lines = [System.IO.File]::ReadAllLines($mainFile.FullName)
            $mainFields = @()
            $fallbackFields = @()
            $inMain = $false
            $inFallback = $false
            foreach ($line in $lines) {
                if ($line -match 'fn error_json\(') { $inMain = $true; continue }
                if (-not $inMain) { continue }
                if ($line -match 'unwrap_or_else') { $inFallback = $true; continue }
                # The normal path writes a JSON literal, so its keys appear as "name": in the source.
                if (-not $inFallback) {
                    foreach ($match in [regex]::Matches($line, '"(?<f>[A-Za-z][A-Za-z0-9_]*)"\s*:')) {
                        $name = $match.Groups['f'].Value
                        if ($mainFields -notcontains $name) { $mainFields += $name }
                    }
                }
                # The fallback builds one long format! string, so its keys are escaped inside that literal:
                # search the whole fallback text for the escaped key names.
                if ($inFallback) {
                    foreach ($name in @('code', 'message', 'traceId', 'suggestion', 'exitCode')) {
                        if ($line.Contains('\"' + $name + '\":') -and $fallbackFields -notcontains $name) { $fallbackFields += $name }
                    }
                }
                if ($inMain -and $line -match '^}') { break }
            }
            $mainFields = @($mainFields | Sort-Object -Unique)
            $fallbackFields = @($fallbackFields | Sort-Object -Unique)
            foreach ($name in $declared) {
                if ($mainFields -notcontains $name) { $problems += ('the contract declares the error field ' + $name + ' but error_json does not write it') }
                if ($fallbackFields -notcontains $name) { $problems += ('the contract declares the error field ' + $name + ' but the JSON fallback does not write it') }
            }
            foreach ($name in $mainFields) {
                if ($declared -notcontains $name) { $problems += ('error_json writes the error field ' + $name + ' but the contract does not declare it') }
            }
            foreach ($name in $fallbackFields) {
                if ($mainFields -notcontains $name) { $problems += ('the JSON fallback writes ' + $name + ' but the normal path does not') }
            }
        }
    }
}

Write-Host ('CLI error JSON contract check: documented fields vs implementation and fallback compared')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' CLI error JSON contract mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the documented fields, the normal path and the fallback path on the same shape.'
    exit 1
}
Write-Host 'OK: the documented CLI error JSON shape matches the implementation and its fallback'
exit 0
