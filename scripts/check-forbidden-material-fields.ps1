param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-forbidden-material-fields.ps1 - user hard constraint: forbidden profile fields must not exist (2026-12-10)
#
# Purpose: the G2 data card states a USER-level hard constraint: gender, birth date (八字的干支生辰),
#   zodiac sign, hobbies, power level, height, body type and the three measurements (bust / waist /
#   hip) must NOT enter the data structures -- not in muse_material, not in the MuseCore contract, not
#   in the OpenAPI contract, not in the server model. The rule is written down, but nothing enforced
#   it: adding a "height" column or a `gender` field later would have passed every gate, silently
#   violating the constraint and changing what the product may infer about a character.
#
# This check scans the data layer (migrations), the server model layer, the Rust core contract and the
# OpenAPI contract for those identifiers. The desktop UI is deliberately NOT scanned: it legitimately
# uses words like "height" for widget geometry, which would be a false positive.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-forbidden-material-fields.ps1
# Exit: 0 = none of the forbidden fields appear; 1 = N occurrences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

# Forbidden identifiers (English spellings that would appear in code / schema). The Chinese display
# names live in documents, which is where the rule is stated -- not in the data model.
$forbidden = @(
    'gender', 'sex_type', 'gender_type',
    'birthday', 'birth_date', 'birth_time', 'zodiac', 'horoscope',
    'hobby', 'hobbies',
    'power_level', 'strength', 'combat_power',
    'height', 'body_type', 'body_shape',
    'bust', 'waist', 'hip', 'bmi'
)
$pattern = '\b(' + (($forbidden | ForEach-Object { [regex]::Escape($_) }) -join '|') + ')\b'

$targets = @(
    @{ Label = 'server migrations'; Path = Join-Path $root 'server\src\main\resources\db\migration'; Filter = '*.sql' },
    @{ Label = 'server model/service'; Path = Join-Path $root 'server\src\main\java'; Filter = '*.java' },
    @{ Label = 'rust core contract'; Path = Join-Path $root 'crates\muse-core\src'; Filter = '*.rs' },
    @{ Label = 'openapi contract'; Path = Join-Path $root 'contracts\muse-openapi.yaml'; Filter = $null }
)

$problems = @()
$scanned = 0
foreach ($target in $targets) {
    if ($target.Filter) {
        if (-not (Test-Path -LiteralPath $target.Path)) { $problems += ('scanned path missing: ' + $target.Path); continue }
        $files = @(Get-ChildItem -LiteralPath $target.Path -Recurse -File -Filter $target.Filter)
    } else {
        if (-not (Test-Path -LiteralPath $target.Path -PathType Leaf)) { $problems += ('scanned file missing: ' + $target.Path); continue }
        $files = @(Get-Item -LiteralPath $target.Path)
    }
    foreach ($file in $files) {
        $scanned++
        $text = [System.IO.File]::ReadAllText($file.FullName)
        foreach ($match in [regex]::Matches($text, $pattern)) {
            $problems += ('forbidden field "' + $match.Groups[1].Value + '" appears in ' + $target.Label + ': ' + $file.FullName.Replace($root + '\', ''))
        }
    }
}

Write-Host ('forbidden material fields check: ' + $scanned + ' file(s) scanned across ' + $targets.Count + ' layers, ' + $forbidden.Count + ' forbidden identifier(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' forbidden field occurrence(s) -- the user hard constraint is violated')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: remove the field (do not invent a value for it); the constraint is stated in docs/数据资料/数据卡.md.'
    exit 1
}
Write-Host 'OK: none of the forbidden profile fields entered the data model or the contracts'
exit 0
