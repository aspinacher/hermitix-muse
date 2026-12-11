param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-user-facing-message-hygiene.ps1 - server messages must not leak technical class names (2026-12-11)
#
# Purpose: every JSON response carries a human-readable `message`, and the client shows it as-is (the Rust
#   client maps a non-2xx response to MuseClientError::Api { code, message, trace_id }, so the server message
#   reaches the user verbatim). The service therefore must not put technical noise into that message.
#
#   A 2026-12-11 audit of the error chain found the following shape:
#     * unknown exceptions are already safe: catch (Exception) answers with the fixed text "服务端内部错误" and
#       logs the full stack with the traceId, so diagnosis stays possible without leaking;
#     * business exceptions (IllegalArgumentException / IllegalStateException) carry our own Chinese text and
#       are safe as well;
#     * but two helpers (MuseServiceSupport.safeMessage and MuseRefreshAdmin.safeMessage) used
#       failure.getClass().getSimpleName() as the FALLBACK when an exception carried no message, which put a
#       Java exception class name (for example a JDBC exception type) into a user-visible message.
#   Those two fallbacks now use a fixed readable text; the traceId remains the diagnostic handle.
#
#   This check keeps that fixed: no server code may use an exception class name as user-facing copy.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-user-facing-message-hygiene.ps1
# Exit: 0 = no technical class name can reach a user-facing message; 1 = N occurrences listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

foreach ($file in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -match 'getClass\(\)\.getSimpleName\(\)') {
            $problems += ($file.Name + ':' + ($i + 1) + ' uses getClass().getSimpleName(), which can put an exception class name into a user-facing message')
        }
    }
}

Write-Host ('user-facing message hygiene check: server sources scanned for exception class names in copy')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' technical-name leak(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: use a fixed readable fallback; keep the full exception in the server log with the traceId.'
    exit 1
}
Write-Host 'OK: server messages cannot leak exception class names'
exit 0
