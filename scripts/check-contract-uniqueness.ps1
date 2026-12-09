# check-contract-uniqueness.ps1 - contract uniqueness wording vs migration unique constraints
#
# Purpose: compare OpenAPI uniqueness wording against FINAL unique constraints in migrations.
# Background: P2-3 found PurposeInput.name said "same user unique" while V8 migration line 31-34
# says uniqueness moved from (owner,name) to (project_id,name); the old index was DROPPED.
# So the contract text was stale, not the implementation.
#
# Usage: pwsh -File scripts/check-contract-uniqueness.ps1
# Exit: 0 = all rules consistent; 1 = mismatch (each listed).

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$migrationDir = Join-Path $root 'server\src\main\resources\db\migration'
$contractPath = Join-Path $root 'contracts\muse-openapi.yaml'

if (-not (Test-Path -LiteralPath $migrationDir -PathType Container)) { throw "migration dir missing" }
if (-not (Test-Path -LiteralPath $contractPath -PathType Leaf)) { throw "contract missing" }

$rules = @(
    [pscustomobject]@{
        Schema = 'PurposeInput'
        Field = 'name'
        Table = 'muse_purpose'
        Columns = @('project_id', 'name')
        Keywords = @('同一项目内唯一', 'project_id')
        Why = 'V8 moved uniqueness from (owner,name) to (project_id,name); old index dropped.'
    },
    [pscustomobject]@{
        Schema = 'ProjectInput'
        Field = 'name'
        Table = 'muse_project'
        Columns = @('owner_user_id', 'name')
        Keywords = @('同一用户内唯一')
        Why = 'uk_muse_project_owner_name = (owner_user_id, name).'
    },
    [pscustomobject]@{
        Schema = 'PreferenceInput'
        Field = 'name'
        Table = 'muse_preference'
        Columns = @('owner_user_id', 'purpose_id', 'scope', 'category', 'name')
        Keywords = @('同一目的', 'scope')
        Why = 'uk_muse_pref_name = (owner_user_id, purpose_id, scope, category, name).'
    },
    [pscustomobject]@{
        Schema = 'TagInput'
        Field = 'name'
        Table = 'muse_tag'
        Columns = @('name')
        Keywords = @('全局唯一')
        Why = 'uk_muse_tag_name = (name), unique across owners.'
    }
)

# Final unique indexes: later CREATE UNIQUE INDEX overrides; explicit DROP INDEX removes.
$indexes = @{}
foreach ($file in Get-ChildItem -LiteralPath $migrationDir -File | Sort-Object Name) {
    $version = [regex]::Match($file.Name, '^V(\d+)').Groups[1].Value
    foreach ($line in [System.IO.File]::ReadAllLines($file.FullName)) {
        $text = $line.Trim()
        if ($text -match '(?i)CREATE UNIQUE INDEX\s+(\w+)\s+ON\s+(\w+)\s*\(([^)]+)\)') {
            $indexName = $matches[1]
            $table = $matches[2]
            $columns = @($matches[3] -split ',' | ForEach-Object { $_.Trim() })
            $key = $table + '|' + ($columns -join ',')
            $indexes[$key] = [pscustomobject]@{ Table = $table; Columns = $columns; Name = $indexName; Version = $version }
        }
        if ($text -match '(?i)DROP INDEX\s+(\w+)') {
            $dropped = $matches[1]
            foreach ($key in @($indexes.Keys)) {
                if ($indexes[$key].Name -eq $dropped) { $indexes.Remove($key) }
            }
        }
    }
}

$contractText = [System.IO.File]::ReadAllText($contractPath)
$problems = @()
foreach ($rule in $rules) {
    $key = $rule.Table + '|' + ($rule.Columns -join ',')
    if (-not $indexes.ContainsKey($key)) {
        $problems += "no final unique constraint for " + $rule.Table + '(' + ($rule.Columns -join ',') + ') (rule ' + $rule.Schema + ')'
        continue
    }
    # Locate the schema block by indentation, then take the field line inside it.
    $contractLines = @($contractText -split "`n")
    $schemaLine = -1
    for ($i = 0; $i -lt $contractLines.Count; $i++) {
        if ($contractLines[$i].Trim() -eq ($rule.Schema + ":")) { $schemaLine = $i; break }
    }
    if ($schemaLine -lt 0) {
        $problems += "schema block not found in contract: " + $rule.Schema
        continue
    }
    $schemaIndent = $contractLines[$schemaLine].Length - $contractLines[$schemaLine].TrimStart().Length
    $candidates = @()
    for ($i = $schemaLine + 1; $i -lt $contractLines.Count; $i++) {
        $line = $contractLines[$i]
        if ($line.Trim() -eq "") { continue }
        $indent = $line.Length - $line.TrimStart().Length
        if ($indent -le $schemaIndent) { break }
        if ($line.Trim().StartsWith($rule.Field + ":")) { $candidates += $line }
    }
    $matched = $false
    foreach ($line in $candidates) {
        $all = $true
        foreach ($keyword in $rule.Keywords) { if (-not $line.Contains($keyword)) { $all = $false } }
        if ($all) { $matched = $true; break }
    }
    if (-not $matched) {
        $problems += "contract wording mismatch: " + $rule.Schema + '.name must mention [' + ($rule.Keywords -join ' / ') + '] (constraint ' + $indexes[$key].Name + ' = (' + ($rule.Columns -join ',') + ')). Rule: ' + $rule.Why
    }
    continue
    $candidates = @($contractText -split "`n" | Where-Object {
        $line = $_
        $line.Contains($rule.Schema) -or $line.Contains($indexes[$key].Name)
    })
    $matched = $false
    foreach ($line in $candidates) {
        if ($line -notmatch 'name:\s*\{') { continue }
        $all = $true
        foreach ($keyword in $rule.Keywords) { if (-not $line.Contains($keyword)) { $all = $false } }
        if ($all) { $matched = $true; break }
    }
    if (-not $matched) {
        $problems += "contract wording mismatch: " + $rule.Schema + '.name must mention [' + ($rule.Keywords -join ' / ') + '] (constraint ' + $indexes[$key].Name + ' = (' + ($rule.Columns -join ',') + ')). Rule: ' + $rule.Why
    }
}

if ($problems.Count -gt 0) {
    Write-Host ('contract uniqueness reconciliation FAILED: ' + $problems.Count + ' issue(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}

Write-Host ('contract uniqueness reconciliation OK: ' + $rules.Count + ' rule(s) consistent with final unique constraints')
exit 0