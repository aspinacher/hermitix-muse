Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-risk-register-coverage.ps1 - every risk-class check script must have a matching risk entry (2026-12-10)
#
# Purpose: this session turned a dozen newly found failure modes into executable checks (BOM, Flyway
#   immutability, duplicate draw prevention, clean-clone verification, README claims ...). A check
#   without a risk entry is a risk that nobody can reason about later -- the register is the place
#   where the reasoning survives. This check runs the other way round: FOR every risk-class check
#   script that exists, the risk register must mention the corresponding risk topic. Adding a new
#   risk check therefore forces a register entry, instead of relying on memory.
#
# Note: the first statement is intentionally NOT a comment -- some file-editing helpers strip a
#   leading '#' from the first line, which would break the script with a confusing parse error.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-risk-register-coverage.ps1
# Exit: 0 = every risk-class check has a register entry; 1 = N missing entries listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$registerPath = Join-Path $root 'docs\评审记录\风险登记册.md'
if (-not (Test-Path -LiteralPath $registerPath -PathType Leaf)) { throw 'risk register missing' }
$register = [System.IO.File]::ReadAllText($registerPath)

# Risk-class checks only: each entry says which risk topic the register must mention.
$rules = @(
    @{ Script = 'scripts/check-ps1-encoding.ps1';        Topic = 'BOM' },
    @{ Script = 'scripts/check-migration-immutability.ps1'; Topic = 'Flyway' },
    @{ Script = 'scripts/check-no-duplicate-draw.ps1';  Topic = '防重复' },
    @{ Script = 'scripts/verify-clean-clone.ps1';        Topic = '干净克隆' },
    @{ Script = 'scripts/check-readme-claims.ps1';      Topic = 'README' }
)

$problems = @()
$checked = 0
foreach ($rule in $rules) {
    $scriptPath = Join-Path $root ($rule.Script -replace '/', '\')
    if (-not (Test-Path -LiteralPath $scriptPath -PathType Leaf)) { continue }
    $checked++
    if (-not $register.Contains($rule.Topic)) {
        $problems += ('risk register does not mention the risk covered by ' + $rule.Script + ' (expected topic: ' + $rule.Topic + ')')
    }
}

Write-Host ('risk register coverage check: ' + $checked + ' risk-class check(s) verified against the register')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' risk check(s) without a register entry')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: add the risk (with its mitigation and the check script) to docs/评审记录/风险登记册.md.'
    exit 1
}
Write-Host 'OK: every risk-class check has a matching register entry'
exit 0
