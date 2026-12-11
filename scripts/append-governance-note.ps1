param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false,
    [Parameter(Mandatory = $true)][ValidateSet('governance', 'handover', 'summary')][string]$Role,
    [Parameter(Mandatory = $true)][string]$NoteFile,
    [Parameter(Mandatory = $true)][string]$Heading
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# append-governance-note.ps1 - append a batch note to the RIGHT governance document (2026-12-10)
#
# Purpose: batch notes belong in three specific documents:
#   governance -> the governance plan volume (docs/方案文档/重构治理规划-...-分卷/...卷02.md)
#   handover   -> the handover volume (开发交接-分卷/...)
#   summary    -> the stage summary volume (docs/交付成果/阶段总结-...-分卷/...)
#   Choosing "the most recently modified non-index markdown file" was WRONG three times: it selected
#   docs/交付成果/发布运行手册.md (the release operating manual), so batch-by-batch notes leaked into a
#   document that must contain only release procedures -- twice pushing it past its byte cap and once
#   making the manual contradict itself. This script resolves the target by ROLE and by explicit
#   name filters, and refuses to touch the runbook.
#
# Usage:
#   powershell -File scripts/append-governance-note.ps1 -Role summary -NoteFile .tmp/note.md -Heading "### 1.36 ..."
#   -DryRun   print the resolved target instead of writing
# Exit: 0 = note appended; 1 = target could not be resolved or write failed (nothing changed).

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$notePath = if ([System.IO.Path]::IsPathRooted($NoteFile)) { $NoteFile } else { Join-Path $root $NoteFile }
if (-not (Test-Path -LiteralPath $notePath -PathType Leaf)) { throw ('note file not found: ' + $notePath) }
$note = [System.IO.File]::ReadAllText($notePath)

$runbookPath = Join-Path $root 'docs\交付成果\发布运行手册.md'
$candidates = @()
switch ($Role) {
    'governance' {
        $candidates = @(Get-ChildItem (Join-Path $root 'docs\方案文档') -Recurse -File -Filter '*卷02.md' |
            Where-Object { $_.FullName -like '*重构治理规划*' -and $_.Name -notlike '*索引.md' } |
            Sort-Object LastWriteTime -Descending)
    }
    'handover' {
        $candidates = @(Get-ChildItem (Join-Path $root '开发交接-分卷') -Recurse -File -Filter '*.md' |
            Where-Object { $_.Name -notlike '*索引.md' } |
            Sort-Object LastWriteTime -Descending)
    }
    'summary' {
        $candidates = @(Get-ChildItem (Join-Path $root 'docs\交付成果') -Recurse -File -Filter '*阶段总结*.md' |
            Where-Object { $_.Name -notlike '*索引.md' -and $_.FullName -ne $runbookPath } |
            Sort-Object LastWriteTime -Descending)
    }
}
if ($candidates.Count -eq 0) { Write-Host ('no target document found for role ' + $Role); exit 1 }
$target = $candidates[0]

# Appending to the most recently touched volume made that volume grow without bound: every batch enlarged the
# same file until it had to be split after the fact (on 2026-12-12 the stage-summary volume passed 15,000 bytes for
# the third time). The note is therefore placed in a FRESH sibling volume whenever appending would push the current
# one past the byte cap, so volumes stay within the cap by construction instead of by repair.
$noteBytes = [System.Text.Encoding]::UTF8.GetByteCount($note)
$capBytes = 15000
$currentBytes = $target.Length
if (($currentBytes + $noteBytes + 2) -gt $capBytes) {
    $family = $target.BaseName -replace '-卷\d+\.md$', ''
    $family = $family -replace '-卷\d+(-卷\d+)*(-[^-]*)?$', ''
    $directory = $target.DirectoryName
    $index = 1
    while (Test-Path -LiteralPath (Join-Path $directory ($family + '-卷' + $index.ToString('00') + '.md'))) { $index++ }
    $newTarget = Join-Path $directory ($family + '-卷' + $index.ToString('00') + '.md')
    Write-Host ('note would exceed the cap (' + ($currentBytes + $noteBytes) + ' B) -> would open a new volume: ' + (Split-Path -Leaf $newTarget))
    if ($DryRun) {
        # A dry run must not touch the disk: report the volume that would be opened and stop here.
        Write-Host ('would append ' + $note.Length + ' bytes with heading ' + $Heading + ' to the new volume')
        exit 0
    }
    $header = @('# ' + $family + ' · 卷 ' + $index.ToString('00'), '', '> 本卷为达到字节上限而自动开出的新卷（追加前判定）。', '')
    [System.IO.File]::WriteAllText($newTarget, (($header -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
    $target = Get-Item $newTarget
}
if ($target.FullName -eq $runbookPath) {
    Write-Host 'refusing to append to the release runbook: it holds release procedures only'
    exit 1
}
Write-Host ('target[' + $Role + ']=' + $target.FullName.Replace($root + '\', '') + ' (' + $target.Length + ' B)')
if ($DryRun) { Write-Host ('would append ' + $note.Length + ' bytes with heading ' + $Heading); exit 0 }

$existing = [System.IO.File]::ReadAllText($target.FullName)
if ($existing.Contains($Heading)) {
    Write-Host ('note already present (' + $Heading + '), nothing to do')
    Remove-Item -LiteralPath $notePath -Force
    exit 0
}
$before = $target.Length
[System.IO.File]::AppendAllText($target.FullName, ([char]10 + $note + [char]10), (New-Object System.Text.UTF8Encoding($false)))
$after = (Get-Item $target.FullName).Length
if ($after -le $before) { Write-Host 'append failed: file did not grow'; exit 1 }
Remove-Item -LiteralPath $notePath -Force
Write-Host ('appended: ' + $before + ' -> ' + $after + ' bytes; note file removed')
if ($after -gt 15000) {
    Write-Host 'WARNING: the target now exceeds the 15,000-byte cap -- split it (scripts/split-oversized-docs.py) before committing'
    exit 1
}
exit 0
