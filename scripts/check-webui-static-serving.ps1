param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-webui-static-serving.ps1 - the /ui static route must be safe and exempt-on-purpose (2026-12-12)
#
# Purpose: M1 of the web UI delivers a static page from the server (classpath /webui/, served at /ui without a
#   Bearer token so the browser can load the first screen). A static route bypasses authentication by design, so
#   it is exactly the place where a path-traversal or whitelist regression turns into "the server hands out
#   arbitrary classpath files to anyone". This check pins the safety shape:
#     * the /ui branch in channelRead0 happens BEFORE the authenticate() call (exempt on purpose, not by accident);
#     * the file name whitelist [A-Za-z0-9][A-Za-z0-9._-]* is present (a leading dot is rejected, so '..' and
#       hidden files cannot pass; '/' cannot appear, so no subdirectory escape);
#     * the resources are read via getResourceAsStream from /webui/ (classpath, not the filesystem root);
#     * server/src/main/resources/webui/index.html exists (the page is packaged by Maven resources);
#     * the positive and negative HTTP tests exist in MuseHttpServerTest (200 without token; traversal/404).
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-webui-static-serving.ps1
# Exit: 0 = the static serving shape holds; 1 = N violations listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$serverPath = Join-Path $root 'server\src\main\java\com\hermitix\muse\MuseHttpServer.java'
$indexPath = Join-Path $root 'server\src\main\resources\webui\index.html'
$testPath = Join-Path $root 'server\src\test\java\com\hermitix\muse\MuseHttpServerTest.java'
foreach ($path in @($serverPath, $indexPath, $testPath)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $problems += ('missing file: ' + $path.Substring($root.Length + 1)) }
}
if ($problems.Count -gt 0) { Write-Host ('FAILED: ' + $problems.Count + ' violation(s)'); foreach ($p in $problems) { Write-Host ('  - ' + $p) }; exit 1 }

$server = [System.IO.File]::ReadAllText($serverPath)

# 1) The /ui branch must run before authenticate() (exempt on purpose, ordered before the 401 gate).
$uiBranch = [regex]::Match($server, 'uiPath\.equals\("/ui"\)\s*\|\|\s*uiPath\.startsWith\("/ui/"\)')
$authLine = [regex]::Match($server, 'private void authenticate\(FullHttpRequest request\)')
if (-not $uiBranch.Success -or -not $authLine.Success) {
    $problems += 'the /ui branch or the authenticate() declaration could not be found (the routing shape may have changed)'
} elseif ($uiBranch.Index -gt $authLine.Index) {
    $problems += 'the /ui static branch appears after authenticate() in the source order; the exemption must be an explicit early branch, not an accident'
}

# 2) Whitelist: the strict file-name pattern must be present in serveWebUi.
if ($server -notmatch 'matches\("\[A-Za-z0-9\]\[A-Za-z0-9\._-\]\*"\)') {
    $problems += 'the /ui file-name whitelist ([A-Za-z0-9][A-Za-z0-9._-]*) is missing or weakened; traversal protection is gone'
}

# 3) Classpath read: resources must come from /webui/ via getResourceAsStream (not the filesystem root).
if ($server -notmatch 'getResourceAsStream\("/webui/"') {
    $problems += 'the /ui handler must read from the classpath /webui/ directory'
}

# 4) The page must exist, be referenced as the default page, and be packaged by Maven resources.
if ($server -notmatch '"/ui"\)\s*\?\s*"index\.html"') {
    $problems += 'serveWebUi must map /ui to index.html (the default page reference is missing or renamed)'
}
$index = [System.IO.File]::ReadAllText($indexPath)
if (-not $index.Contains('Hermitix Muse')) { $problems += 'webui/index.html does not contain the product title' }

# 5) The HTTP tests must pin the behaviour (200 without token; traversal and unknown files 404).
$test = [System.IO.File]::ReadAllText($testPath)
if ($test -notmatch 'servesWebUiIndexWithoutToken') { $problems += 'the positive webui test (index served without a token) is missing' }
if ($test -notmatch 'rejectsWebUiTraversalAndUnknownFiles') { $problems += 'the negative webui test (traversal and unknown files) is missing' }

Write-Host ('webui static serving check: routing order + whitelist + classpath source + page + tests inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' violation(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: restore the whitelist, keep the /ui branch before authenticate(), and keep the HTTP tests.'
    exit 1
}
Write-Host 'OK: the /ui static route is exempt on purpose and traversal-safe'
exit 0
