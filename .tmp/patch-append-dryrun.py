from pathlib import Path

path = Path('scripts/append-governance-note.ps1')
text = path.read_text(encoding='utf-8')

old = """    $newTarget = Join-Path $directory ($family + '-卷' + $index.ToString('00') + '.md')
    $header = @('# ' + $family + ' · 卷 ' + $index.ToString('00'), '', '> 本卷为达到字节上限而自动开出的新卷（追加前判定）。', '')
    [System.IO.File]::WriteAllText($newTarget, (($header -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
    Write-Host ('note would exceed the cap (' + ($currentBytes + $noteBytes) + ' B) -> opening a new volume: ' + (Split-Path -Leaf $newTarget))
    $target = Get-Item $newTarget
"""

new = """    $newTarget = Join-Path $directory ($family + '-卷' + $index.ToString('00') + '.md')
    Write-Host ('note would exceed the cap (' + ($currentBytes + $noteBytes) + ' B) -> would open a new volume: ' + (Split-Path -Leaf $newTarget))
    if ($DryRun) {
        # A dry run must not touch the disk: report the volume that would be opened and stop here.
        Write-Host ('would append ' + $note.Length + ' bytes with heading ' + $Heading + ' to the new volume')
        exit 0
    }
    $header = @('# ' + $family + ' · 卷 ' + $index.ToString('00'), '', '> 本卷为达到字节上限而自动开出的新卷（追加前判定）。', '')
    [System.IO.File]::WriteAllText($newTarget, (($header -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
    $target = Get-Item $newTarget
"""

if old not in text:
    raise SystemExit('BLOCK NOT FOUND')

path.write_text(text.replace(old, new, 1), encoding='utf-8')
print('dry run no longer creates the new volume')
