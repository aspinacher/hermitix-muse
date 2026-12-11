param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-contract-field-consistency.ps1 - contract, Rust core and Java models must expose the same fields (2026-12-11)
#
# Purpose: the path layer of the contract was already cross-checked (OpenAPI paths <-> server routes <->
#   server tests <-> client calls), but the FIELD layer was never verified. A field that exists in one of the
#   three places and is missing in another does not break the path checks: the server serialises what it
#   has, the client deserialises what it expects, and the mismatch only shows up as a silently missing value.
#
#   A 2026-12-11 audit compared the three sides for the field-richest object (Material) and found them
#   identical (19 fields each: OpenAPI camelCase, Rust snake_case, Java camelCase), so the drift risk is real
#   but currently absent -- this check keeps it absent for the objects where a mismatch would hurt.
#   Names are normalised (separators removed, lower-cased), so ownerUserId / owner_user_id are one field.
#
#   Java models come in three shapes and all three are read:
#     * a class with private fields;
#     * a top-level record (components live in the constructor header, e.g. MuseMaterialInput);
#     * a nested record inside another class (e.g. MusePreferenceResolver.Applied).
#   For records the component NAME is the identifier after its type, so "String content" yields "content"
#   and never "String".
#
#   Deliberately NOT compared field-by-field: Purpose, Project, Preference and AppliedPreference. Those are intentional
#   PROJECTIONS between the storage rows and the transport contract -- the words of a purpose live in a
#   separate table (muse_purpose_term) and are expanded into termIds, a project carries a purposeCount
#   aggregate, a preference stores selector/params as JSON columns, and the resolver keeps an internal
#   hitIds list that the service turns into the separate drawReasons map (the response itself only carries
#   id/name/mode/scope/category/effect/matchedCount). Comparing the transport schema directly with the
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-contract-field-consistency.ps1
# Exit: 0 = the three sides expose the same field names; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Normalize-Field {
    param([string]$Name)
    return ($Name -replace '[^A-Za-z0-9]', '').ToLowerInvariant()
}

function Get-OpenApiFields {
    param([string]$SchemaName)
    $lines = [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))
    $fields = @()
    $capturing = $false
    foreach ($line in $lines) {
        if ($line -match ('^\s{4}' + [regex]::Escape($SchemaName) + ':')) { $capturing = $true; continue }
        if ($capturing -and $line -match '^\s{4}[A-Za-z0-9_]+:') { break }
        if ($capturing -and $line -match '^\s{8}([a-zA-Z][a-zA-Z0-9_]*):') { $fields += $Matches[1] }
    }
    return @($fields | Sort-Object -Unique)
}

function Get-RustFields {
    param([string]$StructName)
    $fields = @()
    foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-core\src') -Recurse -File -Filter '*.rs')) {
        $lines = [System.IO.File]::ReadAllLines($file.FullName)
        $capturing = $false
        foreach ($line in $lines) {
            if ($line -match ('pub struct ' + [regex]::Escape($StructName) + '\s*\{')) { $capturing = $true; continue }
            if ($capturing -and $line -match '^\}') { break }
            if ($capturing -and $line -match 'pub\s+([a-z_][a-z0-9_]*)\s*:') { $fields += $Matches[1] }
        }
    }
    return @($fields | Sort-Object -Unique)
}

function Get-RecordComponents {
    param([string]$Text, [string]$RecordName)
    $components = @()
    $match = [regex]::Match($Text, 'record\s+' + [regex]::Escape($RecordName) + '\s*\((?<params>[^)]*)\)')
    if (-not $match.Success) { return $components }
    foreach ($part in ($match.Groups['params'].Value -split ',')) {
        $piece = $part.Trim()
        if (-not $piece) { continue }
        # The component NAME is the last identifier; the text before it is the type.
        if ($piece -match '^[A-Za-z0-9_<>,\.\[\] ]+\s+(?<name>[a-z][a-zA-Z0-9_]*)$') { $components += $Matches['name'] }
    }
    return $components
}

function Get-JavaFields {
    param([string]$ClassName)
    $fields = @()
    $found = $false
    foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
        $text = [System.IO.File]::ReadAllText($file.FullName)
        # A top-level class with the requested name.
        if ($file.BaseName -eq $ClassName) {
            $found = $true
            foreach ($line in ($text -split "`r?`n")) {
                if ($line -match 'private\s+(?:final\s+)?[A-Za-z0-9_<>, ]+\s+([a-z][a-zA-Z0-9_]*)\s*[;=]') { $fields += $Matches[1] }
            }
            $fields += @(Get-RecordComponents $text $ClassName)
        }
        # A nested record with the requested name inside another class.
        if ($text -match ('record\s+' + [regex]::Escape($ClassName) + '\s*\(')) {
            $found = $true
            $fields += @(Get-RecordComponents $text $ClassName)
        }
    }
    if (-not $found) { return @() }
    return @($fields | Sort-Object -Unique)
}

# Objects where a field drift would silently corrupt data (the richest first, then request/response shapes).
$objects = @(
    @{ Schema = 'Material'; Class = 'MuseMaterial' },
    @{ Schema = 'MaterialInput'; Class = 'MuseMaterialInput' },
    @{ Schema = 'MaterialPage'; Class = 'MuseMaterialPage' },
    @{ Schema = 'DrawRequest'; Class = 'MuseDrawRequest' },
    @{ Schema = 'DrawGroup'; Class = 'MuseDrawGroup' },
    @{ Schema = 'DrawResponse'; Class = 'MuseDrawResult' },
    @{ Schema = 'Tag'; Class = 'MuseTag' }
)

$checked = 0
foreach ($object in $objects) {
    $api = @(Get-OpenApiFields $object.Schema)
    $rust = @(Get-RustFields $object.Schema)
    $java = @(Get-JavaFields $object.Class)
    if ($api.Count -eq 0 -or $rust.Count -eq 0 -or $java.Count -eq 0) {
        $problems += ($object.Schema + ': could not read all three sides (openapi=' + $api.Count + ', rust=' + $rust.Count + ', java=' + $java.Count + ')')
        continue
    }
    $checked++
    $apiNorm = @($api | ForEach-Object { Normalize-Field $_ })
    $rustNorm = @($rust | ForEach-Object { Normalize-Field $_ })
    $javaNorm = @($java | ForEach-Object { Normalize-Field $_ })
    foreach ($field in $apiNorm) {
        if ($rustNorm -notcontains $field) { $problems += ($object.Schema + '.' + $field + ' is in the contract but missing from the Rust core struct') }
        if ($javaNorm -notcontains $field) { $problems += ($object.Schema + '.' + $field + ' is in the contract but missing from the Java model') }
    }
    foreach ($field in $rustNorm) {
        if ($apiNorm -notcontains $field) { $problems += ($object.Schema + '.' + $field + ' exists in the Rust core struct but not in the contract') }
    }
    foreach ($field in $javaNorm) {
        if ($apiNorm -notcontains $field) { $problems += ($object.Schema + '.' + $field + ' exists in the Java model but not in the contract') }
    }
}

Write-Host ('contract field consistency check: ' + $checked + ' object(s) compared across OpenAPI / Rust core / Java model')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' field mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: align the three sides (contract <-> Rust core <-> Java model) or drop the field everywhere.'
    exit 1
}
Write-Host 'OK: contract, Rust core and Java models expose the same field names'
exit 0
