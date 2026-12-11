param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-server-message-numbers-not-frozen.ps1 - server limit messages must quote the setting, not a literal (2026-12-12)
#
# Purpose: the server keeps its limits in muse_setting and reports them in readable messages ("素材名称必须为 1～N 个字符").
#   If a message instead contains a literal number, the message lies as soon as an operator changes the setting: the
#   limit moves but the text stays. The desktop client already has a check for this on its side (step 80: CLI help must not
#   freeze a range the server decides); this is the server-side twin of that rule.
#
#   The rule: a message that states an upper bound (最多 / 之间 / 必须为 1～) must build that number from a variable
#   (a setting read or a computed limit), never from a literal in the message text. Numbers that are protocol or format
#   constants are allowed and are listed explicitly below, because they are not configurable limits:
#     * 0～65535      -- the TCP port range;
#     * 64            -- the internal user-id length;
#     * 8             -- the label merge-chain hop guard;
#     * HTTP status codes (404/405/400/401) and "!= 1" affected-row checks.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-server-message-numbers-not-frozen.ps1
# Exit: 0 = no frozen limit in a server message; 1 = N messages listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

# A message states a limit when it contains one of these phrases; the number right after it must come from a variable.
$limitPhrases = @('最多', '之间', '必须为 1～', '最多关联', '最多 ')
# Numbers that are protocol or format constants rather than configurable limits.
$allowedLiterals = @('0～65535', '最多 64 个字符', '> 8', '!= 1')

$checked = 0
foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    for ($index = 0; $index -lt $lines.Length; $index++) {
        $line = $lines[$index]
        if ($line -notmatch 'throw new (IllegalArgumentException|HttpError)\(') { continue }
        $hasPhrase = $false
        foreach ($phrase in $limitPhrases) {
            if ($line.Contains($phrase)) { $hasPhrase = $true; break }
        }
        if (-not $hasPhrase) { continue }
        $checked++
        $allowed = $false
        foreach ($literal in $allowedLiterals) {
            if ($line.Contains($literal)) { $allowed = $true; break }
        }
        if ($allowed) { continue }
        # A literal number inside the message text is a frozen limit: the text must build it from a variable instead.
        $messagePart = $line
        $match = [regex]::Match($messagePart, '"(?<msg>[^"]*)"')
        if ($match.Success) { $messagePart = $match.Groups['msg'].Value }
        # Numbers glued to a variable (e.g. "1～" + nameMax) are fine; only a standalone literal number is a problem.
        if ($messagePart -match '\d{2,}' -and $messagePart -notmatch '\+ \w') {
            $problems += ($file.Name + ':' + ($index + 1) + ' states a limit with a literal number: ' + $line.Trim())
        }
    }
}

Write-Host ('server message number check: ' + $checked + ' limit message(s) inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' frozen limit number(s) in server messages')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: build the number from the setting value (a variable), not from a literal in the message.'
    exit 1
}
Write-Host 'OK: every server limit message quotes a variable, not a frozen literal'
exit 0
