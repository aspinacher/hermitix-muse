from pathlib import Path

path = Path('scripts/append-governance-note.ps1')
text = path.read_text(encoding='utf-8')

old = """$target = $candidates[0]
"""

new = """$target = $candidates[0]

# Appending to the most recently touched volume made that volume grow without bound: every batch enlarged the
# same file until it had to be split after the fact (on 2026-12-12 the stage-summary volume passed 15,000 bytes for
# the third time). The note is therefore placed in a FRESH sibling volume whenever appending would push the current
# one past the byte cap, so volumes stay within the cap by construction instead of by repair.
$noteBytes = [System.Text.Encoding]::UTF8.GetByteCount($note)
$capBytes = 15000
$currentBytes = $target.Length
if (($currentBytes + $noteBytes + 2) -gt $capBytes) {
    $family = $target.BaseName -replace '-卷\\d+\\.md$', ''
    $family = $family -replace '-卷\\d+(-卷\\d+)*(-[^-]*)?$', ''
    $directory = $target.DirectoryName
    $index = 1
    while (Test-Path -LiteralPath (Join-Path $directory ($family + '-卷' + $index.ToString('00') + '.md'))) { $index++ }
    $newTarget = Join-Path $directory ($family + '-卷' + $index.ToString('00') + '.md')
    $header = @('# ' + $family + ' · 卷 ' + $index.ToString('00'), '', '> 本卷为达到字节上限而自动开出的新卷（追加前判定）。', '')
    [System.IO.File]::WriteAllText($newTarget, (($header -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
    Write-Host ('note would exceed the cap (' + ($currentBytes + $noteBytes) + ' B) -> opening a new volume: ' + (Split-Path -Leaf $newTarget))
    $target = Get-Item $newTarget
}
"""

if old not in text:
    raise SystemExit('ANCHOR NOT FOUND')

path.write_text(text.replace(old, new, 1), encoding='utf-8')
print('append-governance-note now opens a fresh volume when the cap would be exceeded')
