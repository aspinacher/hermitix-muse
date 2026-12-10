param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$Verify = $false,
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# gitee-token-from-git.ps1 - provide the Gitee API token from the git credential setup (2026-12-11)
#
# Purpose: releasing needs a Gitee personal access token, and scripts/release-muse.ps1 expects it in the
#   GITEE_TOKEN environment variable (or the -Token parameter) and deliberately never stores it. This
#   machine already authenticates every Gitee git operation through a global git configuration entry of the
#   form "url.https://<user>:<token>@gitee.com/.insteadOf = https://gitee.com/", so the SAME token is the
#   API token. This script reads it from there and exports it into the CURRENT process environment as
#   GITEE_TOKEN, so a release can run without ever writing the secret to disk or to a file.
#
#   Safety properties:
#     * the token is never printed, never written to a file, and never passed as a command-line argument
#       (command lines are visible to other processes and land in shell history);
#     * only the current process and its children see it -- exporting it at user or machine scope would
#       persist the secret on disk, so this script deliberately does NOT do that;
#     * -Verify performs a harmless identity check against the Gitee API and reports only the account name.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/gitee-token-from-git.ps1 -Verify
#   powershell -NoProfile -ExecutionPolicy Bypass -Command "& scripts/gitee-token-from-git.ps1; scripts/release-muse.ps1 -Version 0.4.0"
# Exit: 0 = the token was exported (and verified when -Verify was given); 1 = no usable token was found.

function Get-GiteeTokenFromGitConfig {
    $raw = git config --global --get-regexp '^url\..*gitee\.com' 2>$null | Out-String
    if ([string]::IsNullOrWhiteSpace($raw)) { return $null }
    $match = [regex]::Match($raw, 'https://([^:]+):([^@\s]+)@gitee\.com')
    if (-not $match.Success) { return $null }
    return [pscustomobject]@{ User = $match.Groups[1].Value; Token = $match.Groups[2].Value }
}

$credential = Get-GiteeTokenFromGitConfig
if ($null -eq $credential -or [string]::IsNullOrWhiteSpace($credential.Token)) {
    Write-Host '未在全局 git 配置中找到 Gitee 凭据（形如 url.https://<user>:<token>@gitee.com/.insteadOf）。'
    Write-Host '请设置环境变量 GITEE_TOKEN（或向 scripts/release-muse.ps1 传 -Token），或先在 git 中配置该凭据。'
    exit 1
}

if ($DryRun) {
    Write-Host ('dry-run: 将从全局 git 配置注入 Gitee 令牌（账号 ' + $credential.User + '，长度 ' + $credential.Token.Length + '），不打印明文。')
    exit 0
}

$env:GITEE_TOKEN = $credential.Token
Write-Host ('GITEE_TOKEN 已注入当前进程环境（账号 ' + $credential.User + '，长度 ' + $credential.Token.Length + '；未打印、未落盘）。')

if ($Verify) {
    try {
        $me = Invoke-RestMethod -Uri 'https://gitee.com/api/v5/user' -Headers @{ Authorization = 'token ' + $env:GITEE_TOKEN } -TimeoutSec 20
        Write-Host ('验证通过：Gitee API 身份 = ' + $me.login)
    } catch {
        Write-Host ('验证失败：Gitee API 未接受该令牌（' + $_.Exception.GetType().Name + '）。')
        exit 1
    }
}

exit 0
