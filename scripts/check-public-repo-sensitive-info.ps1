param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-public-repo-sensitive-info.ps1 - keep credentials and internal addresses out of tracked files (2026-12-11)
#
# Purpose: this repository is published to a PUBLIC GitHub mirror as well as a private Gitee remote, so
#   every tracked file must be safe to read by strangers. A 2026-12-11 audit before the first public push
#   scanned all 473 tracked files and found:
#     * NO real credential (the "assigned secret" hits were the documented default development token and a
#       unit-test fixture; the token-shaped patterns had zero hits);
#     * but INTERNAL ADDRESSES in 23 files -- 10.110.120.10 (the dev01 test host), 10.110.110.9 (the
#       Windows system proxy) and a few neighbours. Four of them were SCRIPT DEFAULTS, which is a real
#       defect: anyone cloning the project would have their scripts pointed at someone else's private host.
#       Those defaults are now MUSE_DEV_HOST-driven with an RFC 5737 placeholder (192.0.2.10).
#
#   Rules enforced here:
#     1. credential-shaped values (GitHub/GitLab/OpenAI/AWS tokens, private key blocks, password-bearing
#        connection strings) must not appear in ANY tracked file;
#     2. private addresses (10.x, 192.168.x) must not appear in scripts or in CURRENT documents -- they may
#        stay in HISTORICAL records (archived volumes, stage summaries, handover and changelog volumes,
#        experiment log) because those are dated facts of what happened, not instructions to connect;
#     3. RFC 5737 documentation ranges (192.0.2.x, 198.51.100.x, 203.0.113.x) are the sanctioned
#        placeholders and are always allowed.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-public-repo-sensitive-info.ps1
# Exit: 0 = nothing unsafe for a public repository; 1 = N findings listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Get-TrackedFiles {
    $list = @()
    foreach ($line in @(git -c core.quotepath=false -C $root ls-files)) {
        if ($line) { $list += $line }
    }
    return $list
}

function Test-HistoricalRecord {
    param([string]$Path)
    return ($Path -match '归档' -or $Path -match '分卷' -or $Path -match '阶段总结' -or $Path -match 'CHANGELOG' -or $Path -match '实验记录' -or $Path -match '开发交接')
}

$credentialPatterns = [ordered]@{
    'github/gitlab token' = 'gh[pousr]_[A-Za-z0-9]{20,}|glpat-[A-Za-z0-9_-]{20,}'
    'openai-style key' = '\bsk-[A-Za-z0-9]{20,}'
    'aws access key' = '\bAKIA[0-9A-Z]{16}\b'
    'private key block' = '-----BEGIN [A-Z ]*PRIVATE KEY-----'
    'password in connection string' = '(?i)(jdbc|mysql|postgres(?:ql)?|mongodb(?:\+srv)?):[^\s"'']*://[^:"''\s]+:[^@"''\s]+@'
}
$privateAddressPattern = '\b(?:10\.(?:\d{1,3}\.){2}\d{1,3}|192\.168\.\d{1,3}\.\d{1,3})\b'
$placeholderPattern = '\b(?:192\.0\.2|198\.51\.100|203\.0\.113)\.\d{1,3}\b'

$files = Get-TrackedFiles
$checked = 0
foreach ($relative in $files) {
    if ($relative -match '\.(png|jpg|jpeg|gif|ico|jar|exe|zip|pdf|woff2?|ttf|bin)$') { continue }
    $full = Join-Path $root ($relative -replace '/', '\')
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { continue }
    $checked++
    $text = [System.IO.File]::ReadAllText($full)

    foreach ($name in $credentialPatterns.Keys) {
        if ([regex]::IsMatch($text, $credentialPatterns[$name])) {
            $problems += ($relative + ' contains a credential-shaped value (' + $name + ')')
        }
    }

    if (-not (Test-HistoricalRecord $relative)) {
        $masked = [regex]::Replace($text, $placeholderPattern, 'PLACEHOLDER')
        foreach ($match in [regex]::Matches($masked, $privateAddressPattern)) {
            $problems += ($relative + ' contains an internal address (' + $match.Groups[0].Value + '); use an environment variable or an RFC 5737 placeholder')
        }
    }
}

Write-Host ('public repository sensitive-info check: ' + $checked + ' tracked text file(s) scanned')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' finding(s) that must not be published')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: move the value to an environment variable, replace the address with an RFC 5737 placeholder, or (for dated history) keep it only in the archive volumes.'
    exit 1
}
Write-Host 'OK: no credential-shaped value and no internal address outside the historical archive'
exit 0
