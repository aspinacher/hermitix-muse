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
#   The comparison is DISCOVERED, not hand-listed: every schema in the contract that has a same-named Rust
#   core struct and a Java model (Muse<Schema> class, or a nested record with the schema name) is compared.
#   A new schema therefore becomes guarded as soon as it exists on all three sides, without editing this
#   script. Names are normalised (separators removed, lower-cased), so ownerUserId / owner_user_id are one field.
#
#   Java models come in three shapes and all three are read:
#     * a class with private fields;
#     * a top-level record (components live in the constructor header, e.g. MuseMaterialInput);
#     * a nested record inside another class (e.g. MusePreferenceResolver.Applied).
#   For records the component NAME is the identifier after its type, so "String content" yields "content"
#   and never "String".
#
#   EXCLUDED (intentional projections between the storage rows and the transport contract -- documented in
#   the contract header so readers do not mistake them for drift):
#     Category    -- the storage row keeps searchQuery/sortOrder/enabled, the transport view exposes query plus runtime counters;
#     Project     -- purposeCount is an aggregate, ownerUserId is storage-only;
#     Preference  -- selector/params are stored as selector_json / params_json columns;
#     AppliedPreference -- the resolver's internal record also carries hitIds (it only feeds drawReasons).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-contract-field-consistency.ps1
# Exit: 0 = the three sides expose the same field names; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Normalize-Field {
    param([string]$Name)
    return ($Name -replace '[^A-Za-z0-9]', '').ToLowerInvariant()
}

function Get-ContractSchemaNames {
    $lines = [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))
    $names = @()
    $inComponents = $false
    $inSchemas = $false
    foreach ($line in $lines) {
        # The schema list lives under components -> schemas. A response schema NAME may also appear as a
        # path-item key (for example the bootstrap response), so the scan must stay inside that block.
        if ($line -match '^components:') { $inComponents = $true; continue }
        if ($inComponents -and $line -match '^\S') { break }
        if (-not $inComponents) { continue }
        if ($line -match '^\s{2}schemas:') { $inSchemas = $true; continue }
        if ($inSchemas -and $line -match '^\s{2}[A-Za-z0-9_]+:') { break }
        if ($inSchemas -and $line -match '^\s{4}([A-Za-z0-9_]+):') { $names += $Matches[1] }
    }
    return @($names | Sort-Object -Unique)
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
    $found = $false
    foreach ($file in (Get-ChildItem (Join-Path $root 'crates\muse-core\src') -Recurse -File -Filter '*.rs')) {
        $lines = [System.IO.File]::ReadAllLines($file.FullName)
        $capturing = $false
        foreach ($line in $lines) {
            if ($line -match ('pub struct ' + [regex]::Escape($StructName) + '\s*\{')) { $capturing = $true; $found = $true; continue }
            if ($capturing -and $line -match '^\}') { break }
            if ($capturing -and $line -match 'pub\s+([a-z_][a-z0-9_]*)\s*:') { $fields += $Matches[1] }
        }
    }
    if (-not $found) { return @() }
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
        if ($file.BaseName -eq $ClassName) {
            $found = $true
            foreach ($line in ($text -split "`r?`n")) {
                if ($line -match 'private\s+(?:final\s+)?[A-Za-z0-9_<>, ]+\s+([a-z][a-zA-Z0-9_]*)\s*[;=]') { $fields += $Matches[1] }
            }
            $fields += @(Get-RecordComponents $text $ClassName)
        }
        if ($text -match ('record\s+' + [regex]::Escape($ClassName) + '\s*\(')) {
            $found = $true
            $fields += @(Get-RecordComponents $text $ClassName)
        }
    }
    if (-not $found) { return @() }
    return @($fields | Sort-Object -Unique)
}

# Intentional projections, with the reason each one is excluded from the field-by-field comparison.
$excluded = @{
    'Category' = 'storage row keeps searchQuery/sortOrder/enabled while the transport view exposes query plus the runtime cachedCount/builtinCount counters'
    'Purpose' = 'termIds is expanded from the separate muse_purpose_term table; ownerUserId is storage-only'
    'Project' = 'purposeCount is an aggregate; ownerUserId is storage-only'
    'Preference' = 'selector/params are stored as selector_json / params_json columns'
    'AppliedPreference' = 'the resolver internal record also carries hitIds, which only feeds drawReasons'
}

$checked = 0
$skippedProjection = @()
$skippedOneSide = @()
$skippedNoType = @()
foreach ($schema in (Get-ContractSchemaNames)) {
    $api = @(Get-OpenApiFields $schema)
    $rust = @(Get-RustFields $schema)
    $java = @(Get-JavaFields ('Muse' + $schema))
    if ($java.Count -eq 0) { $java = @(Get-JavaFields $schema) }
    if ($excluded.ContainsKey($schema)) { $skippedProjection += $schema; continue }
    if ($api.Count -eq 0 -or $rust.Count -eq 0 -or $java.Count -eq 0) {
        # Report instead of silently skipping: a schema that only exists on one side (an inline/composite
        # type) still gets a one-sided check against the Rust core, and a schema with no matching type at
        # all is listed so a stale contract entry cannot hide.
        if ($api.Count -gt 0 -and $rust.Count -gt 0) {
            $checked++
            $apiNorm = @($api | ForEach-Object { Normalize-Field $_ })
            $rustNorm = @($rust | ForEach-Object { Normalize-Field $_ })
            foreach ($field in $apiNorm) {
                if ($rustNorm -notcontains $field) { $problems += ($schema + '.' + $field + ' is in the contract but missing from the Rust core struct') }
            }
            $skippedOneSide += $schema
        } else {
            $skippedNoType += $schema
        }
        continue
    }
    $checked++
    $apiNorm = @($api | ForEach-Object { Normalize-Field $_ })
    $rustNorm = @($rust | ForEach-Object { Normalize-Field $_ })
    $javaNorm = @($java | ForEach-Object { Normalize-Field $_ })
    foreach ($field in $apiNorm) {
        if ($rustNorm -notcontains $field) { $problems += ($schema + '.' + $field + ' is in the contract but missing from the Rust core struct') }
        if ($javaNorm -notcontains $field) { $problems += ($schema + '.' + $field + ' is in the contract but missing from the Java model') }
    }
    foreach ($field in $rustNorm) {
        if ($apiNorm -notcontains $field) { $problems += ($schema + '.' + $field + ' exists in the Rust core struct but not in the contract') }
    }
    foreach ($field in $javaNorm) {
        if ($apiNorm -notcontains $field) { $problems += ($schema + '.' + $field + ' exists in the Java model but not in the contract') }
    }
}

Write-Host ('contract field consistency check: ' + $checked + ' object(s) compared (three-way where all sides exist, one-sided against the Rust core otherwise)')
Write-Host ('  intentional projections (excluded, documented in the contract header): ' + $skippedProjection.Count + ' -> ' + (($skippedProjection | Sort-Object) -join ', '))
Write-Host ('  one-sided types (contract + Rust core only, checked one-sided): ' + $skippedOneSide.Count + ' -> ' + (($skippedOneSide | Sort-Object) -join ', '))
Write-Host ('  contract-only schemas (no matching type on either side): ' + $skippedNoType.Count + ' -> ' + (($skippedNoType | Sort-Object) -join ', '))
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' field mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: align the three sides (contract <-> Rust core <-> Java model) or drop the field everywhere.'
    exit 1
}
Write-Host 'OK: contract, Rust core and Java models expose the same field names'
exit 0
