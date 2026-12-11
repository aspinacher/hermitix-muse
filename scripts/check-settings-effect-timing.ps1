param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-settings-effect-timing.ps1 - the inventory's effect timing must match the code (2026-12-11)
#
# Purpose: "生效时机" is the column an operator reads before changing a value: a key read once at startup needs
#   a process restart, a key read per request takes effect on the next request. The inventory derives that column
#   from the sources, but a stale table would quietly tell an operator to restart when it is not needed (or the
#   other way round, which is worse: a change that appears to work but is ignored).
#
#   This check recomputes the timing for every listed key and compares it with the table:
#     * a key mentioned in MuseServerApplication (the startup path) must be marked 启动期;
#     * a key mentioned elsewhere in the server sources must be marked 请求期;
#     * a key the server never mentions must be marked 仅随 bootstrap 下发客户端.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-settings-effect-timing.ps1
# Exit: 0 = the effect timing column matches the code; 1 = N mismatches listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$tablePath = Join-Path $root 'docs\方案文档\设置键总表.md'
if (-not (Test-Path -LiteralPath $tablePath -PathType Leaf)) {
    $problems += 'docs\方案文档\设置键总表.md is missing (run scripts/generate-settings-key-inventory.ps1)'
} else {
    $serverSources = @()
    foreach ($source in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
        $serverSources += [pscustomobject]@{
            name = $source.Name
            text = [System.IO.File]::ReadAllText($source.FullName)
        }
    }
    $startup = @($serverSources | Where-Object { $_.name -eq 'MuseServerApplication.java' })
    $other = @($serverSources | Where-Object { $_.name -ne 'MuseServerApplication.java' })

    $tableText = [System.IO.File]::ReadAllText($tablePath)
    $rows = @()
    foreach ($match in [regex]::Matches($tableText, '(?m)^\|\s*`(?<k>[a-z][a-z0-9_.]*)`\s*\|(?<rest>[^\r\n]*)\|\s*$')) {
        $rows += [pscustomobject]@{ key = $match.Groups['k'].Value; row = $match.Value }
    }
    if ($rows.Count -eq 0) {
        $problems += 'the inventory table lists no settings keys'
    }
    foreach ($row in $rows) {
        $expected = '仅随 bootstrap 下发客户端（服务端不直接读取）'
        foreach ($source in $startup) {
            if ($source.text.Contains($row.key)) { $expected = '启动期（改后需重启进程）'; break }
        }
        if ($expected -like '仅随*') {
            foreach ($source in $other) {
                if ($source.text.Contains($row.key)) { $expected = '请求期（改后下次请求即生效）'; break }
            }
        }
        if (-not $row.row.Contains($expected)) {
            $problems += ('the inventory marks ' + $row.key + ' with a different effect timing than the code implies (expected ' + $expected + ')')
        }
    }
}

Write-Host 'settings effect timing check: inventory timings compared with the server sources'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' effect timing mismatch(es)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: run scripts/generate-settings-key-inventory.ps1 after moving a setting read.'
    exit 1
}
Write-Host 'OK: every settings key in the inventory carries the effect timing the code implies'
exit 0
