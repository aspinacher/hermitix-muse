param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-webui-login-flow.ps1 - web login must be env-configured, constant-time, and free of baked credentials (2026-12-12)
#
# Purpose: M2 adds username+password login (POST /api/web/login) that exchanges credentials for the API Bearer token.
#   The credentials are TEST DATA supplied through the environment (MUSE_WEB_USERNAME / MUSE_WEB_PASSWORD). A user
#   instruction (2026-12-12) is explicit: the test values must NOT be hardcoded anywhere in source or page. This check
#   pins the honest shape:
#     * MuseConfig reads both env vars WITHOUT a code default (getOrDefault with a literal would be a baked credential);
#     * the login branch sits before authenticate() in the source order (exempt on purpose, like the /ui static route);
#     * webLogin compares BOTH username and password with MessageDigest.isEqual (constant-time, non-short-circuit);
#     * an unconfigured server answers 503 with a message naming the env vars (no hint of any default);
#     * the page calls /api/web/login and never embeds the test username literal;
#     * the HTTP tests pin success, wrong-password 401, unconfigured 503, and missing-field 400.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-webui-login-flow.ps1
# Exit: 0 = the login flow shape holds; 1 = N violations listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$configPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseConfig.java'
$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
$pagePath = Join-Path $root 'server\src\main\resources\webui\index.html'
$testPath = Join-Path $root 'server\src\test\java\com\hermitix\muse\MuseHttpServerTest.java'
foreach ($path in @($configPath, $serverPath, $pagePath, $testPath)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $problems += ('missing file: ' + $path.Substring($root.Length + 1)) }
}
if ($problems.Count -gt 0) { Write-Host ('FAILED: ' + $problems.Count + ' violation(s)'); foreach ($p in $problems) { Write-Host ('  - ' + $p) }; exit 1 }

$config = [System.IO.File]::ReadAllText($configPath)
$server = [System.IO.File]::ReadAllText($serverPath)
$page = [System.IO.File]::ReadAllText($pagePath)
$test = [System.IO.File]::ReadAllText($testPath)

# 1) Env-driven credentials without hardcoded defaults. MuseConfig reads from its Map<String,String> env
#    parameter (the public entry passes System.getenv()), so the read shape is env.get("MUSE_WEB_...").
foreach ($name in @('MUSE_WEB_USERNAME', 'MUSE_WEB_PASSWORD')) {
    if ($config -notmatch ('env\.get\("' + $name + '"\)')) {
        $problems += ('MuseConfig must read ' + $name + ' from the environment')
    }
    if ($config -match ('getOrDefault\("' + $name + '"')) {
        $problems += ('MuseConfig must not use getOrDefault for ' + $name + ' (a fallback would bake the credential into source)')
    }
    if ($config -match ('\"' + $name + '\"\s*,\s*\"')) {
        $problems += ('MuseConfig must not embed a default value for ' + $name + ' (credentials come from the environment only)')
    }
}

# 2) Login branch before authenticate (source order), like the /ui static exemption.
$loginBranch = [regex]::Match($server, '"/api/web/login"\.equals\(path\)')
$authDecl = [regex]::Match($server, 'private void authenticate\(FullHttpRequest request\)')
if (-not $loginBranch.Success) {
    $problems += 'the /api/web/login route branch is missing from the server'
} elseif ($authDecl.Success -and $loginBranch.Index -gt $authDecl.Index) {
    $problems += 'the /api/web/login branch appears after authenticate() in source order; the exemption must be an explicit early branch'
}

# 3) Constant-time comparison of BOTH fields inside webLogin.
$webLogin = [regex]::Match($server, '(?s)private ApiResponse webLogin\(.*?\n    \}')
if (-not $webLogin.Success) {
    $problems += 'the webLogin method could not be located'
} else {
    $isEqualCount = ([regex]::Matches($webLogin.Value, 'MessageDigest\.isEqual')).Count
    if ($isEqualCount -lt 2) {
        $problems += ('webLogin must compare username and password with MessageDigest.isEqual (found ' + $isEqualCount + ' comparison(s))')
    }
    if ($webLogin.Value -notmatch '503') {
        $problems += 'webLogin must answer an unconfigured server with 503 naming the environment variables'
    }
}
if ($server -notmatch '网页登录未配置') {
    $problems += 'the unconfigured-login message (网页登录未配置) is missing from the server'
}

# 4) The page calls the endpoint and never embeds the test username.
if ($page -notmatch '/api/web/login') {
    $problems += 'webui/index.html must call /api/web/login for the login flow'
}
if ($page -match 'aspinacher') {
    $problems += 'webui/index.html embeds the test username literal; credentials must come from the server environment only'
}
# Scan only the credential-bearing surfaces: config, server, app wiring, and the page. Other sources may mention the
# public repository URL (e.g. a User-Agent contact), which is not a credential.
foreach ($surface in @('MuseConfig.java', 'MuseHttpServer.java', 'MuseServerApplication.java')) {
    $surfacePath = Join-Path $root ('server\src\main\java\com\hermitix\muse\' + $surface)
    if ((Test-Path -LiteralPath $surfacePath -PathType Leaf) -and (([System.IO.File]::ReadAllText($surfacePath)) -match 'aspinacher')) {
        $problems += ($surface + ' embeds the test username literal; credentials must come from the environment only')
    }
}

# 5) The HTTP tests pin the four behaviours.
foreach ($testName in @('webLoginExchangesCredentialsForApiToken', 'webLoginRejectsWrongPasswordAndUnconfiguredServer', 'webLoginRequiresBothFields')) {
    if ($test -notmatch $testName) { $problems += ('the login test ' + $testName + ' is missing from MuseHttpServerTest') }
}

Write-Host ('webui login flow check: env-driven credentials + branch order + constant-time compare + page wiring + tests inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' violation(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep credentials in the environment, compare constant-time, and keep the page free of account literals.'
    exit 1
}
Write-Host 'OK: the web login flow is environment-configured and free of baked credentials'
exit 0
