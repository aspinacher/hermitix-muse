$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'docs\交付成果\阶段总结-2026-12-09-第三批-分卷'
$source = Get-ChildItem $dir -File -Filter '*.md' | Where-Object { $_.Length -gt 15360 -and $_.Name -notlike '*索引*' } | Select-Object -First 1
if (-not $source) { Write-Output 'no oversized summary volume'; exit 0 }
$lines = [System.IO.File]::ReadAllLines($source.FullName)
Write-Output ('source=' + $source.Name + ' bytes=' + $source.Length + ' lines=' + $lines.Length)

# Move the trailing section (and everything after it) into a new sibling volume: the automated splitter cannot re-split
# a volume whose headings have already been demoted to level 3, so this last step is a content-level split.
$cut = -1
for ($i = 0; $i -lt $lines.Length; $i++) {
    if ($lines[$i] -match '^###\s+1\.91\s') { $cut = $i; break }
}
if ($cut -lt 0) { Write-Output 'no trailing section to move'; exit 1 }
Write-Output ('cut_at_line=' + ($cut + 1) + ' ' + $lines[$cut].Trim())

$head = $lines[0..($cut - 1)]
$tail = $lines[$cut..($lines.Length - 1)]
$base = [System.IO.Path]::GetFileNameWithoutExtension($source.Name)
$newName = $base + '-卷02.md'
$newPath = Join-Path $dir $newName
if (Test-Path $newPath) { Write-Output ('target already exists: ' + $newName); exit 1 }

$newHeader = @(
    '# ' + $base + ' · 卷 2/2（人工续切）',
    '',
    '> 本卷为自动切分后仍超上限时的**人工续切卷**：自动切分器无法再切已降级标题的卷，故把末尾小节移到本卷。',
    ''
)
[System.IO.File]::WriteAllText($newPath, ((($newHeader + $tail) -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText($source.FullName, (($head -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
Write-Output ('new_volume=' + $newName + ' bytes=' + (Get-Item $newPath).Length)
Write-Output ('kept_volume=' + $source.Name + ' bytes=' + (Get-Item $source.FullName).Length)
