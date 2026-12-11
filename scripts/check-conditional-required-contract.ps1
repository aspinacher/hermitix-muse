param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-conditional-required-contract.ps1 - conditional required fields must be machine-readable (2026-12-11)
#
# Purpose: a field that is required only under a condition (for example "category is required when
#   scope=category") cannot be expressed with a flat OpenAPI required list, and OpenAPI 3.0.3 has no if/then.
#   The usual fallback is to mention the rule in prose, which a client generator cannot act on: it generates a
#   request without the field and the server answers 400. A 2026-12-11 audit found exactly that case --
#   PreferenceInput described "scope=category 时必填" only in the field description while the server rejects
#   such a request with 400 (MusePreferenceAdmin). The contract now states the rule structurally with oneOf.
#
#   This check keeps a small explicit table of the conditional-required points and verifies BOTH sides of each
#   entry:
#     * the contract schema must express the condition with oneOf or anyOf (machine-readable);
#     * the server must still contain the matching conditional validation (so a table entry cannot rot into
#       "the contract demands something the server never checks").
#   Adding a new conditional-required rule to the server therefore requires adding a table row, and the check
#   fails until the contract expresses it.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-conditional-required-contract.ps1
# Exit: 0 = every conditional-required rule is expressed structurally and still enforced; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# Schema -> the file and the message fragment of the server-side conditional validation.
$rules = @(
    @{ Schema = 'PreferenceInput'; File = 'server\src\main\java\com\hermitix\muse\service\MusePreferenceAdmin.java'; Marker = '范围为 category 时必须指定分类' }
)

$contractLines = [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))

foreach ($rule in $rules) {
    $schemaStart = -1
    for ($i = 0; $i -lt $contractLines.Length; $i++) {
        if ($contractLines[$i] -match ('^    ' + [regex]::Escape($rule.Schema) + ':')) { $schemaStart = $i; break }
    }
    if ($schemaStart -lt 0) {
        $problems += ('the contract has no schema named ' + $rule.Schema)
        continue
    }
    $schemaEnd = $contractLines.Length
    for ($i = $schemaStart + 1; $i -lt $contractLines.Length; $i++) {
        if ($contractLines[$i] -match '^    [A-Za-z0-9_]+:') { $schemaEnd = $i; break }
    }
    $schemaText = ($contractLines[$schemaStart..($schemaEnd - 1)]) -join "`n"
    # Match the KEY, not the word: a comment such as "用 oneOf 表达" must not satisfy the assertion.
    $hasOneOf = @($schemaText -split "`n" | Where-Object { $_ -match '^\s+oneOf:\s*$' }).Count -gt 0
    $hasAnyOf = @($schemaText -split "`n" | Where-Object { $_ -match '^\s+anyOf:\s*$' }).Count -gt 0
    if (-not $hasOneOf -and -not $hasAnyOf) {
        $problems += ('the contract schema ' + $rule.Schema + ' does not express its conditional required field with oneOf/anyOf (only prose is machine-readable to nobody)')
    }

    $serverFile = Join-Path $root $rule.File
    if (-not (Test-Path -LiteralPath $serverFile -PathType Leaf)) {
        $problems += ('the server file for ' + $rule.Schema + ' is missing: ' + $rule.File)
        continue
    }
    $serverText = [System.IO.File]::ReadAllText($serverFile)
    if (-not $serverText.Contains($rule.Marker)) {
        $problems += ('the server no longer contains the conditional validation for ' + $rule.Schema + ' (expected the message fragment "' + $rule.Marker + '")')
    }
}

Write-Host ('conditional required contract check: ' + $rules.Count + ' conditional-required rule(s) checked (contract oneOf/anyOf + server validation marker)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' conditional-required problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: express the condition with oneOf/anyOf in the contract, and keep the server validation in place.'
    exit 1
}
Write-Host 'OK: every conditional-required rule is machine-readable in the contract and still enforced by the server'
exit 0
