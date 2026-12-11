param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-accessible-name-coverage.ps1 - text inputs and drop-downs must expose an accessible name (2026-12-11)
#
# Purpose: WCAG 2.2 AA requires every interactive control to expose an accessible name. A 2026-12-11 audit
#   of the GTK4 desktop client counted 93 interactive controls (55 buttons, 16 entries, 11 drop-downs,
#   5 check buttons, 5 toggle buttons, 1 text view) against only 9 accessible descriptions, all of them bound
#   to the global shortcut table -- so roughly 10% of the controls had a screen-reader name, and the inputs
#   (the ones a screen-reader user meets first) had none. A tooltip is not an accessible name.
#
#   This check requires every TEXT-INPUT and DROP-DOWN control (gtk::Entry / gtk::TextView / gtk::DropDown)
#   to be followed by an accessible_name call. Buttons created with with_label already carry their visible
#   label, so they are not listed here. A drop-down shows its current option, but the control itself still
#   needs a name so a screen reader can say what the control is for ("分类筛选", not just "全部分类").
#   The accessible name is set by ui_shortcuts::accessible_name, which is deliberately separate from
#   ui_shortcuts::describe: describe binds a shortcut action (name and key hint must share one source), while
#   an input has no shortcut and its purpose name is an independent concern.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-accessible-name-coverage.ps1
# Exit: 0 = every text input and drop-down has an accessible name; 1 = N controls without one listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()
$checked = 0

foreach ($file in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
    $lines = [System.IO.File]::ReadAllLines($file.FullName)
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i] -notmatch 'gtk::(Entry|TextView)::new' -and $lines[$i] -notmatch 'gtk::DropDown::(new|from_strings)') { continue }
        $var = 'unknown'
        if ($lines[$i] -match 'let\s+(?:mut\s+)?(\w+)\s*=') { $var = $Matches[1] }
        elseif ($lines[$i] -match '(\w+)\s*:\s*gtk::(Entry|TextView)::new') { $var = $Matches[1] }
        elseif ($lines[$i] -match '(\w+)\s*:\s*gtk::DropDown::(new|from_strings)') { $var = $Matches[1] }
        $windowEnd = [Math]::Min($i + 8, $lines.Length)
        $named = $false
        for ($j = $i + 1; $j -lt $windowEnd; $j++) {
            if ($lines[$j] -match ('accessible_name\(&' + [regex]::Escape($var) + '\b')) { $named = $true; break }
        }
        # A control created as a struct field (for example new_project_name: gtk::Entry::new()) is named
        # elsewhere in the code, because the field is only reachable through the assembled Ui value.
        if (-not $named -and $var -ne 'unknown') {
            foreach ($other in (Get-ChildItem (Join-Path $root 'apps\desktop\src') -Recurse -File -Filter '*.rs')) {
                $otherText = [System.IO.File]::ReadAllText($other.FullName)
                if ($otherText -match ('accessible_name\(&(?:[A-Za-z_][A-Za-z0-9_]*\.)?' + [regex]::Escape($var) + '\b')) { $named = $true; break }
            }
        }
        $checked++
        if (-not $named) {
            $problems += ($file.Name + ':' + ($i + 1) + ' the ' + $lines[$i].Trim() + ' (variable ' + $var + ') has no accessible_name call nearby')
        }
    }
}

Write-Host ('accessible name coverage check: ' + $checked + ' text input / drop-down control(s) inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' text input / drop-down control(s) without an accessible name')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: call crate::ui_shortcuts::accessible_name(&<widget>, "<purpose>") right after creating the control.'
    exit 1
}
Write-Host 'OK: every text input and drop-down exposes an accessible name'
exit 0
