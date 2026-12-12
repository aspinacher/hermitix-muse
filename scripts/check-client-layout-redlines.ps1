param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-client-layout-redlines.ps1 - desktop client must respect the layout red lines (2026-12-11)
#
# Purpose: a user instruction (2026-12-11, relayed through the shared research library) sets three hard
#   requirements for every client-side project:
#     (1) no accidental DOUBLE WINDOW;
#     (2) sensible layout: content-vs-controls proportion, spacing, responsive breakpoints and a minimum
#         window size;
#     (3) control-size red lines: clickable targets >= 24x24 CSS px, touch targets 44x44pt, desktop buttons
#         around the 32px scale, and buttons must NOT dominate the interface -- the main content area must
#         keep at least 60% of the horizontal space and the toolbar must stay within 1/5 of the viewport.
#   This project is a GTK4 desktop app (not Electron), so the Electron-specific fallbacks do not apply, but
#   the RED LINES do. A 2026-12-11 audit found:
#     * double window: GTK's gtk::Application is globally unique per application_id, so a second launch
#       activates the running instance instead of opening a second window -- as long as NON_UNIQUE is not set;
#     * minimum window size: MISSING (only two child dialogs had a default size) -> added 720x560;
#     * buttons: .btn-primary padding 8px, .btn-soft / .tool-btn padding 6px -> heights in the 28..32px range,
#       i.e. >= 24px (WCAG 2.2 AA target) and not oversized;
#     * content proportion: the draw page uses a Paned whose fixed configuration side is 352px wide, so at
#       the 1280px default width the result area keeps ~72% of the width, and the responsive rule stacks
#       the panes below 880px so the narrow layout never squeezes the content column.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-client-layout-redlines.ps1
# Exit: 0 = every checked red line holds; 1 = N violations listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

function Read-Source {
    param([string]$Relative)
    $path = Join-Path $root $Relative
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw ($Relative + ' missing') }
    return [System.IO.File]::ReadAllText($path)
}

$main = Read-Source 'apps\desktop\src\main.rs'
$build = Read-Source 'apps\desktop\src\ui_build.rs'
$css = Read-Source 'apps\desktop\src\ui_css.rs'

# (1) double window: the application must be globally unique (application_id) and must not opt out.
if ($main -notmatch 'application_id\s*\(\s*"') {
    $problems += 'the desktop app has no gtk::Application application_id, so single-instance behaviour is undefined'
}
if ($main -match 'NON_UNIQUE') {
    $problems += 'the desktop app sets G_APPLICATION_NON_UNIQUE, which allows a second instance (double window)'
}
if ($main -notmatch 'gtk::Application::builder') {
    $problems += 'the desktop app does not use gtk::Application (no unique-instance semantics)'
}

# (2) minimum window size: the main window must declare a lower bound of at least 640x480.
$minMatch = [regex]::Match($build, 'window\.set_size_request\(\s*(\d+)\s*,\s*(\d+)\s*\)')
if (-not $minMatch.Success) {
    $problems += 'the main window declares no minimum size (set_size_request)'
} else {
    $minWidth = [int]$minMatch.Groups[1].Value
    $minHeight = [int]$minMatch.Groups[2].Value
    if ($minWidth -lt 640 -or $minHeight -lt 480) {
        $problems += ('the main window minimum size ' + $minWidth + 'x' + $minHeight + ' is below the 640x480 floor')
    }
}

# (3a) button size: the vertical padding of every button style must imply a height in [24, 44] px.
foreach ($match in [regex]::Matches($css, '\.(btn-[a-z]+|tool-btn)\s*\{[^}]*padding:\s*(\d+)px\s+(\d+)px')) {
    $selector = $match.Groups[1].Value
    $vertical = [int]$match.Groups[2].Value
    $height = $vertical * 2 + 14
    if ($height -lt 24) {
        $problems += ('button style .' + $selector + ' implies a height of about ' + $height + 'px, below the 24px minimum target')
    }
    if ($height -gt 44) {
        $problems += ('button style .' + $selector + ' implies a height of about ' + $height + 'px, above the 44px red line (buttons must not dominate)')
    }
}

# (3b) content proportion: the fixed configuration side must not take more than 40% of the default width,
# so the result/content area keeps at least 60%.
$defaultWidth = [int]([regex]::Match($build, 'default_width\((\d+)\)').Groups[1].Value)
$configWidth = [int]([regex]::Match($build, 'set_width_request\((\d+)\)').Groups[1].Value)
if ($defaultWidth -le 0 -or $configWidth -le 0) {
    $problems += 'could not read the default window width or the configuration pane width'
} else {
    $share = [Math]::Round(100 * $configWidth / $defaultWidth, 1)
    if ($share -gt 40) {
        $problems += ('the configuration side takes ' + $share + '% of the default width, leaving the content area below 60%')
    }
}

# (3c) toolbar vertical share: topbar + page tabs must stay within 1/5 of the minimum viewport height.
#   Everything is extracted from the source: root margin-top, root Box spacing, and the vertical paddings of
#   .topbar and .page-tabs in the CSS. The content-row height is NOT in the CSS (GTK4 sizes rows from the
#   theme), so it uses THEME_ROW_MIN = 36px -- the libadwaita button minimum height -- as an explicitly
#   declared assumption. Runtime confirmation of the real pixel heights is scheduled with the W-11 narrow
#   window screenshot session (screen unlock required); this static budget is the conservative data plane.
$themeRowMin = 36
$marginMatch = [regex]::Match($build, 'root\.set_margin_top\((\d+)\)')
$spacingMatch = [regex]::Match($build, 'gtk::Box::new\(gtk::Orientation::Vertical,\s*(\d+)\)')
$topbarPad = [int]([regex]::Match($css, '\.topbar\s*\{[^}]*padding:\s*(\d+)px').Groups[1].Value)
$tabsPad = [int]([regex]::Match($css, '\.page-tabs\s*\{[^}]*padding:\s*(\d+)px').Groups[1].Value)
if (-not $marginMatch.Success -or -not $spacingMatch.Success -or $topbarPad -le 0 -or $tabsPad -le 0) {
    $problems += 'could not extract the toolbar chrome values (root margin, spacing, .topbar/.page-tabs paddings)'
} elseif ($minHeight -gt 0) {
    $chrome = [int]$marginMatch.Groups[1].Value + (2 * $topbarPad) + (2 * $tabsPad) + [int]$spacingMatch.Groups[1].Value
    $toolbar = $chrome + (2 * $themeRowMin)
    $budget = [Math]::Floor($minHeight / 5)
    if ($toolbar -gt $budget) {
        $problems += ('the toolbar (topbar + page tabs) occupies about ' + $toolbar + 'px of the ' + $minHeight + 'px minimum viewport, above the 1/5 budget of ' + $budget + 'px')
    }
}

Write-Host ('client layout red lines check: single-instance + minimum size + button heights + content share + toolbar share inspected')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' violation(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep the gtk::Application unique, declare a minimum window size, keep button padding within the 24..44px band and keep the fixed side under 40% of the default width.'
    exit 1
}
Write-Host 'OK: the desktop client respects the single-instance, minimum-size, button-size and content-share red lines'
exit 0
