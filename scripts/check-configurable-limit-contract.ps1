param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-configurable-limit-contract.ps1 - configurable length limits must be declared on the field they limit (2026-12-11)
#
# Purpose: every length and count limit in the service is read from muse_setting (the "no hard-coded limits"
#   rule), so a number written into the contract is only the CURRENT default and can change in the database.
#   Two mistakes were found on 2026-12-11:
#     * MaterialInput declared all of its limits (name 120, summary 20/2000, tags 8/24) inside the DESCRIPTION of
#       the `category` field -- the fields the limits actually apply to (name / summary / tags) carried no
#       constraint at all, so a client generated from the contract had no idea how long a name may be;
#     * the note fields (HistoryPatch / DrawResponse / HistoryItemSchema) wrote maxLength: 500 without saying
#       that the real limit is the history.note.max.length setting, so the number looked authoritative.
#
#   This check keeps three rules:
#     (a) every server-side limit key that the service reads (setting("*.max.length")) must be mentioned somewhere
#         in the contract, so a new setting key cannot be added without telling the contract about it;
#     (b) every contract field that declares maxLength must describe where the limit comes from (a setting key
#         or the phrase "上限为设置"), so a written number is never mistaken for the authoritative limit;
#     (c) the input schemas must declare the length constraints ON the fields they limit (name / summary), not
#         only somewhere else in the schema.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-configurable-limit-contract.ps1
# Exit: 0 = the configurable limits are declared in the right place and explained; 1 = N problems listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$contractText = [System.IO.File]::ReadAllText((Join-Path $root 'contracts\muse-openapi.yaml'))
$contractLines = [System.IO.File]::ReadAllLines((Join-Path $root 'contracts\muse-openapi.yaml'))

# (a) server-side limit keys must be mentioned in the contract.
$limitKeys = @()
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, 'setting\("(?<k>[a-z.]*\.max\.length)"\)')) { $limitKeys += $match.Groups['k'].Value }
}
$limitKeys = @($limitKeys | Sort-Object -Unique)
foreach ($key in $limitKeys) {
    if (-not $contractText.Contains($key)) {
        $problems += ('the server reads the limit setting ' + $key + ' but the contract never mentions it')
    }
}

# (b) a declared maxLength must explain where the limit comes from.
$schema = ''
for ($i = 0; $i -lt $contractLines.Length; $i++) {
    $line = $contractLines[$i]
    if ($line -match '^    ([A-Za-z0-9_]+):') { $schema = $Matches[1] }
    if ($line -notmatch '^        [a-zA-Z][a-zA-Z0-9_]*: \{' -or $line -notmatch 'maxLength') { continue }
    if ($line -notmatch 'description:') {
        $problems += ($schema + ' has a maxLength field with no description, so the limit source is unexplained')
        continue
    }
    if ($line -notmatch '上限为设置' -and $line -notmatch '[a-z]\.[a-z.]*\.max\.length') {
        $problems += ($schema + ' has a maxLength field whose description does not say that the limit comes from a setting')
    }
}

# (c) the input schemas must declare the limits on the fields they limit.
$inputSchemas = @('MaterialInput', 'MaterialImportItem', 'ProjectInput', 'PurposeInput', 'PreferenceInput')
foreach ($name in $inputSchemas) {
    $start = -1
    for ($i = 0; $i -lt $contractLines.Length; $i++) {
        if ($contractLines[$i] -match ('^    ' + [regex]::Escape($name) + ':')) { $start = $i; break }
    }
    if ($start -lt 0) { $problems += ('the contract has no schema named ' + $name); continue }
    $end = $contractLines.Length
    for ($i = $start + 1; $i -lt $contractLines.Length; $i++) {
        if ($contractLines[$i] -match '^    [A-Za-z0-9_]+:') { $end = $i; break }
    }
    $body = ($contractLines[$start..($end - 1)]) -join "`n"
    foreach ($field in @('name', 'summary')) {
        $fieldLine = [regex]::Match($body, '(?m)^        ' + $field + ': \{[^\}]*\}')
        if (-not $fieldLine.Success) { continue }
        if ($fieldLine.Value -notmatch 'maxLength' -and $fieldLine.Value -notmatch 'minLength') {
            $problems += ($name + '.' + $field + ' declares no length constraint on the field itself (the limit must live on the field it limits)')
        }
    }
}

Write-Host ('configurable limit contract check: ' + $limitKeys.Count + ' server limit key(s), ' + $inputSchemas.Count + ' input schema(s) inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' configurable-limit problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: declare each limit on the field it limits, and say which setting provides the real value.'
    exit 1
}
Write-Host 'OK: configurable limits are declared on the field they limit and their source setting is documented'
exit 0
