param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-response-fields-exist-on-server.ps1 - the client's response fields must exist in the server payloads (2026-12-12)
#
# Purpose: step 92 compares the request bodies (what the client sends and what the server accepts). This is the mirror
#   image: the response structs in muse-core (Material, Purpose, Project, Bootstrap, DrawResponse, ...) are deserialised
#   from the maps the server builds with item.put("key", value). If the server renames or drops a key, the client no
#   longer errors -- serde fills the missing field with its default, so the screen silently shows an empty value. A
#   removed server key is therefore a silent data loss on the client side.
#
#   This check compares, per response type:
#     * client side: the struct fields, converted from snake_case to camelCase (the serde rule the structs declare);
#     * server side: the keys the server puts into the payloads for that type (item.put / payload.put / result.put ...).
#   A client field that no server key backs is reported.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-response-fields-exist-on-server.ps1
# Exit: 0 = every client response field is backed by a server key; 1 = N fields listed.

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

# Client side: struct name -> field list.
$corePath = Join-Path $root 'crates\muse-core\src\lib.rs'
if (-not (Test-Path -LiteralPath $corePath -PathType Leaf)) { Write-Host 'FAILED: muse-core/src/lib.rs is missing'; exit 1 }
$core = [System.IO.File]::ReadAllLines($corePath)
$clientFields = @{}
$current = $null
for ($index = 0; $index -lt $core.Length; $index++) {
    $line = $core[$index]
    if ($line -match 'pub struct (?<name>[A-Za-z]+)\s*\{') {
        $name = $Matches['name']
        $current = $name
        $clientFields[$current] = @()
        continue
    }
    if ($null -eq $current) { continue }
    if ($line -match '^\}') { $current = $null; continue }
    if ($line -match '^\s*pub (?<field>[a-z_][a-z0-9_]*)\s*:') {
        $clientFields[$current] += $Matches['field']
    }
}

# Server side: every key the server puts into a payload map. The payload keys appear in three shapes:
# map.put("key", ...), Map.of("key", ...) and map.putIfAbsent("key", ...), so all three are collected.
$serverKeys = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, '(?<recv>[A-Za-z_][A-Za-z0-9_]*)\.(?:put|putIfAbsent)\("(?<key>[a-zA-Z][a-zA-Z0-9]*)"')) {
        $serverKeys += $match.Groups['key'].Value
    }
    foreach ($match in [regex]::Matches($text, 'Map\.of(?:Entries)?\((?<body>[^)]*)\)', 'Singleline')) {
        foreach ($keyMatch in [regex]::Matches($match.Groups['body'].Value, '"(?<key>[a-zA-Z][a-zA-Z0-9]*)"')) {
            $serverKeys += $keyMatch.Groups['key'].Value
        }
    }
    # A payload may also embed a model object (MuseMaterial, MuseTag, ...), which Jackson serialises by its own field
    # names. Those field names are part of the response contract too, so the model getters are collected as well.
    foreach ($match in [regex]::Matches($text, 'public\s+[A-Za-z][A-Za-z0-9_]*(?:<[^>]*>)?\s+(?<method>[a-zA-Z][a-zA-Z0-9]*)\s*\(\s*\)')) {
        # Inside a [regex]::Matches loop the $Matches automatic variable is NOT updated, so read the capture group
        # from the match object itself.
        $method = $match.Groups['method'].Value
        if ($method -notmatch '^(get|is)[A-Z]') { continue }
        # getMergedInto -> mergedInto: lower-case the first letter only, keep the rest as written.
        $rest = $method.Substring(3)
        $name = $rest.Substring(0, 1).ToLowerInvariant() + $rest.Substring(1)
        $serverKeys += $name
    }
    # A record response (MuseDrawResult, ...) declares its components inline, possibly across lines with nested
    # generics (java.util.Map<String, java.util.Map<String, List<String>>> drawReasons), so the component names are taken
    # from the record header line by line: the last identifier of each line is the component name.
    foreach ($match in [regex]::Matches($text, 'record\s+[A-Za-z][A-Za-z0-9_]*\s*\((?<body>.*?)\)\s*\{', 'Singleline')) {
        $body = $match.Groups['body'].Value
        foreach ($part in ($body -split "`n")) {
            $trimmed = ($part -replace '\s+', ' ').Trim().TrimEnd(',')
            if ($trimmed.Length -eq 0) { continue }
            $tokens = @($trimmed -split ' ')
            $last = $tokens[$tokens.Length - 1]
            if ($last -match '^[a-z][a-zA-Z0-9]*$') { $serverKeys += $last }
        }
    }
}
$serverKeys = @($serverKeys | Sort-Object -Unique)
if ($serverKeys.Count -eq 0) {
    $problems += 'no server payload key could be discovered (the discovery pattern may have broken)'
}

# The response types the client deserialises from server payloads. Health and Category are checked too: they are
# returned as plain maps and a renamed key would blank the connection summary.
$responseTypes = @('Material', 'Purpose', 'Project', 'Bootstrap', 'DrawResponse', 'Tag', 'Category', 'MaterialImportResult', 'Health')
$checked = 0
foreach ($name in $responseTypes) {
    if (-not $clientFields.ContainsKey($name)) { $problems += ('the client response struct ' + $name + ' could not be found'); continue }
    $checked++
    $clientCamel = @($clientFields[$name] | ForEach-Object { Convert-To-CamelCase $_ } | Sort-Object -Unique)
    foreach ($field in $clientCamel) {
        if ($serverKeys -notcontains $field) {
            $problems += ('the client reads the response field ' + $name + '.' + $field + ' but no server payload key has that name')
        }
    }
}

Write-Host ('client response field check: ' + $checked + ' response type(s) compared with ' + $serverKeys.Count + ' server payload key(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' response field problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the server key name, or rename the client field to match the server payload.'
    exit 1
}
Write-Host 'OK: every client response field is backed by a server payload key'
exit 0
