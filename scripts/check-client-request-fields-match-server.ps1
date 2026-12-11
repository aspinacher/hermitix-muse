param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-request-fields-match-server.ps1 - the client's request bodies must match the server's input records (2026-12-12)
#
# Purpose: the client sends the input structs from muse-core (MaterialInput, PurposeInput, ProjectInput,
#   PreferenceInput, DrawRequest) as JSON, and the server deserialises them into the matching Java records
#   (MuseMaterialInput, MusePurposeInput, ...). The field names must agree: the Rust structs use snake_case fields and
#   rely on #[serde(rename_all = "camelCase")], while the Java records already use camelCase component names. If one side
#   gains or renames a field without the other, the server silently receives null (or ignores the value) and the user sees
#   data that "saved" but was not stored -- a failure mode no field-layer check catches today.
#
#   This check compares, per request type:
#     * client side: the struct fields, converted from snake_case to camelCase (the serde rule the structs declare);
#     * server side: the record components;
#   and reports any field present on one side only.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-request-fields-match-server.ps1
# Exit: 0 = every request type has the same field set on both sides; 1 = N differences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Convert-To-CamelCase {
    param([string]$Name)
    $parts = $Name -split '_'
    $result = $parts[0]
    for ($index = 1; $index -lt $parts.Length; $index++) {
        if ($parts[$index].Length -gt 0) { $result += $parts[$index].Substring(0, 1).ToUpperInvariant() + $parts[$index].Substring(1) }
    }
    return $result
}

# Client side: struct name -> field list (snake_case in the source).
$corePath = Join-Path $root 'crates\muse-core\src\lib.rs'
if (-not (Test-Path -LiteralPath $corePath -PathType Leaf)) { Write-Host 'FAILED: muse-core/src/lib.rs is missing'; exit 1 }
$core = [System.IO.File]::ReadAllLines($corePath)
$clientFields = @{}
$current = $null
for ($index = 0; $index -lt $core.Length; $index++) {
    $line = $core[$index]
    if ($line -match 'pub struct (?<name>[A-Za-z]+)\s*\{') {
        $name = $Matches['name']
        if ($name -in @('MaterialInput', 'PurposeInput', 'ProjectInput', 'PreferenceInput', 'DrawRequest')) {
            $current = $name
            $clientFields[$current] = @()
        } else {
            $current = $null
        }
        continue
    }
    if ($null -eq $current) { continue }
    if ($line -match '^\}') { $current = $null; continue }
    if ($line -match '^\s*pub (?<field>[a-z_][a-z0-9_]*)\s*:') {
        $clientFields[$current] += $Matches['field']
    }
}

# Server side: record name -> component list.
$serverRecords = @{
    'MaterialInput'   = 'MuseMaterialInput.java'
    'PurposeInput'    = 'MusePurposeInput.java'
    'ProjectInput'    = 'MuseProjectInput.java'
    'PreferenceInput' = 'MusePreferenceInput.java'
}
$serverFields = @{}
foreach ($entry in $serverRecords.GetEnumerator()) {
    $path = Join-Path $root ('server\src\main\java\com\hermitix\muse\model\' + $entry.Value)
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $problems += ('the server input record ' + $entry.Value + ' is missing'); continue }
    $text = [System.IO.File]::ReadAllText($path)
    $recordName = 'Muse' + $entry.Key
    # The record component list may span lines and contain generic types (List<String> tags), so take everything from the
    # opening parenthesis to the closing ") {" and take the LAST identifier of each comma-separated part (the component
    # name; the type comes first in a Java record).
    $match = [regex]::Match($text, 'public\s+record\s+' + [regex]::Escape($recordName) + '\s*\((?<body>.*?)\)\s*\{', 'Singleline')
    if (-not $match.Success) { $problems += ('the server input record ' + $entry.Key + ' could not be parsed'); continue }
    $fields = @()
    foreach ($part in ($match.Groups['body'].Value -split ',')) {
        $trimmed = ($part -replace '\s+', ' ').Trim()
        if ($trimmed.Length -eq 0) { continue }
        $tokens = @($trimmed -split ' ')
        $last = $tokens[$tokens.Length - 1]
        if ($last -match '^[A-Za-z][A-Za-z0-9_]*$') { $fields += $last }
    }
    $serverFields[$entry.Key] = $fields
}

$checked = 0
foreach ($name in @('MaterialInput', 'PurposeInput', 'ProjectInput', 'PreferenceInput')) {
    if (-not $clientFields.ContainsKey($name)) { $problems += ('the client struct ' + $name + ' could not be found'); continue }
    if (-not $serverFields.ContainsKey($name)) { continue }
    $checked++
    $clientCamel = @($clientFields[$name] | ForEach-Object { Convert-To-CamelCase $_ } | Sort-Object -Unique)
    $serverCamel = @($serverFields[$name] | Sort-Object -Unique)
    foreach ($field in $clientCamel) {
        if ($serverCamel -notcontains $field) { $problems += ('the client ' + $name + ' sends the field ' + $field + ' but the server record has no such component') }
    }
    foreach ($field in $serverCamel) {
        if ($clientCamel -notcontains $field) { $problems += ('the server record ' + $name + ' expects the field ' + $field + ' but the client struct never sends it') }
    }
}

Write-Host ('client request field check: ' + $checked + ' request type(s) compared field by field')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' request field difference(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: rename or add the field on both sides (the client uses camelCase JSON names).'
    exit 1
}
Write-Host 'OK: every request type has the same field set on the client and the server'
exit 0
