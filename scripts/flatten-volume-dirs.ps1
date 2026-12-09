param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# flatten-volume-dirs.ps1 - keep split-volume directories ONE level deep (2026-12-10)
#
# Purpose: each time a volume was split again, the splitter created another '<name>-分卷' directory
#   NEXT TO the file it was splitting. Repeated over the session this nested the tree four levels deep
#   and pushed the longest path to 264 characters -- past the Windows MAX_PATH limit, so git could
#   not even index the files ("Filename too long"). This script moves every file out of nested
#   '-分卷' directories into the TOP volume directory of its family and removes the empty nested
#   directories, so path length stays bounded no matter how often a document is re-split.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/flatten-volume-dirs.ps1
#   -DryRun   report what would move, change nothing
# Exit: 0 = the tree is (now) flat; 1 = something still exceeds the path budget.

# Path budget: keep every markdown path comfortably below the Windows MAX_PATH (260) limit.
$MaxPathChars = 240

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

function Get-TopVolumeDirs {
    $all = @(Get-ChildItem -LiteralPath $root -Recurse -Directory -Filter '*-分卷' -ErrorAction SilentlyContinue)
    $tops = @()
    foreach ($dir in $all) {
        if ($dir.Parent.Name -like '*-分卷') { continue }
        $tops += $dir
    }
    return $tops
}

$moved = 0
foreach ($top in (Get-TopVolumeDirs)) {
    $nested = @(Get-ChildItem -LiteralPath $top.FullName -Recurse -Directory -Filter '*-分卷' -ErrorAction SilentlyContinue)
    foreach ($dir in $nested) {
        $files = @(Get-ChildItem -LiteralPath $dir.FullName -Recurse -File -ErrorAction SilentlyContinue)
        foreach ($file in $files) {
            $target = Join-Path $top.FullName $file.Name
            if (Test-Path -LiteralPath $target) {
                $base = [System.IO.Path]::GetFileNameWithoutExtension($file.Name)
                $ext = $file.Extension
                $index = 2
                do {
                    $target = Join-Path $top.FullName ($base + '-' + $index + $ext)
                    $index++
                } while (Test-Path -LiteralPath $target)
            }
            $relativeFrom = $file.FullName.Replace((Get-Location).Path + '\', '')
            $relativeTo = $target.Replace((Get-Location).Path + '\', '')
            if ($DryRun) {
                Write-Host ('would move: ' + $relativeFrom + ' -> ' + $relativeTo)
            } else {
                Move-Item -LiteralPath $file.FullName -Destination $target -Force
            }
            $moved++
        }
    }
    if (-not $DryRun) {
        foreach ($dir in @(Get-ChildItem -LiteralPath $top.FullName -Recurse -Directory -Filter '*-分卷' -ErrorAction SilentlyContinue | Sort-Object { $_.FullName.Length } -Descending)) {
            if (@(Get-ChildItem -LiteralPath $dir.FullName -Recurse -File -ErrorAction SilentlyContinue).Count -eq 0) {
                Remove-Item -LiteralPath $dir.FullName -Recurse -Force -Confirm:$false
            }
        }
    }
}

Write-Host ('flatten-volume-dirs: ' + $moved + ' file(s) ' + $(if ($DryRun) { 'would be moved' } else { 'moved' }))

$tooLong = @(Get-ChildItem -LiteralPath $root -Recurse -File -Filter '*.md' -ErrorAction SilentlyContinue | Where-Object { $_.FullName.Length -gt $MaxPathChars })
if ($tooLong.Count -gt 0) {
    Write-Host ('FAILED: ' + $tooLong.Count + ' markdown path(s) still exceed ' + $MaxPathChars + ' characters:')
    foreach ($file in ($tooLong | Sort-Object { $_.FullName.Length } -Descending | Select-Object -First 5)) {
        Write-Host ('  - ' + $file.FullName.Length + ' chars: ' + $file.FullName.Replace($root + '\', ''))
    }
    exit 1
}
Write-Host ('OK: every markdown path is within ' + $MaxPathChars + ' characters')
exit 0
