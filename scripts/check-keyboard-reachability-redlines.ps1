param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-keyboard-reachability-redlines.ps1 - keyboard users must be able to reach every control (2026-12-11)
#
# Purpose: the shared GTK4 specialty document (D:\WorkSpace\模型助手\docs\行业实践\GTK4桌面专项-可及性与键盘导航.md)
#   settled the focus-order question with authoritative sources: the GNOME HIG says "keyboard focus sequence
#   follows the internal widget tree", GTK3's set_focus_chain was deprecated in 3.24 and does not exist in GTK4,
#   and gtk_widget_set_focus_child is meant for widget implementers only. For an application that only composes
#   stock widgets, that means three red lines:
#     (a) no focus-chain manipulation at all (set_focus_child / set_focus_chain / focus_child);
#     (b) nothing may be pushed out of the Tab chain (set_can_focus(false) / set_focusable(false) /
#         set_focus_on_click(false)) -- a control the keyboard cannot reach is invisible to keyboard users;
#     (c) the stylesheet must not erase the focus ring (outline: none / box-shadow: none), because the default
#         GTK theme is what draws it.
#   grab_focus is deliberately NOT forbidden: focusing a widget programmatically is a normal operation and is
#   not focus-chain manipulation.
#
#   A 2026-12-11 audit found the desktop client already clean on all three (0 hits each), so this check locks in
#   that state and turns a regression into a gate failure instead of a silent accessibility loss.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-keyboard-reachability-redlines.ps1
# Exit: 0 = no keyboard-reachability red line is violated; 1 = N violations listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Get-SourceFiles {
    return @(Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')
}

$files = Get-SourceFiles

# (a) focus-chain manipulation is not allowed in an application that only composes stock widgets.
foreach ($pattern in @('set_focus_child', 'set_focus_chain', 'focus_child')) {
    foreach ($hit in ($files | Select-String -SimpleMatch $pattern)) {
        $problems += ($hit.Filename + ':' + $hit.LineNumber + ' uses ' + $pattern + ' (GTK4 has no focus chain; set_focus_child is for widget implementers only)')
    }
}

# (b) nothing may be removed from the Tab chain.
foreach ($pattern in @('set_can_focus(false', 'set_focusable(false', 'set_focus_on_click(false')) {
    foreach ($hit in ($files | Select-String -SimpleMatch $pattern)) {
        $problems += ($hit.Filename + ':' + $hit.LineNumber + ' uses ' + $pattern + ', which removes the control from the keyboard focus chain')
    }
}

# (c) the stylesheet must not erase the focus ring that the GTK theme draws.
foreach ($pattern in @('outline: none', 'outline:none', 'box-shadow: none', 'box-shadow:none')) {
    foreach ($hit in ($files | Select-String -SimpleMatch $pattern)) {
        $problems += ($hit.Filename + ':' + $hit.LineNumber + ' erases the focus ring in the stylesheet (' + $pattern + ')')
    }
}

Write-Host ('keyboard reachability red lines check: focus-chain manipulation / Tab-chain removal / focus-ring erasure inspected across ' + $files.Count + ' desktop source file(s)')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' keyboard-reachability red line violation(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the Tab order equal to the widget tree order, keep every control focusable, and let the theme draw the focus ring.'
    exit 1
}
Write-Host 'OK: keyboard users can reach every control (no focus-chain manipulation, nothing removed from the Tab chain, focus ring intact)'
exit 0
