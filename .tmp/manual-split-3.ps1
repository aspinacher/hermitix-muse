$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$source = Get-ChildItem (Join-Path $root 'docs') -Recurse -File -Filter '*.md' | Where-Object { $_.Length -gt 15360 -and $_.Name -notlike '*索引*' } | Select-Object -First 1
if (-not $source) { Write-Output 'no oversized document'; exit 0 }
$lines = [System.IO.File]::ReadAllLines($source.FullName)
Write-Output ('source=' + $source.Name + ' bytes=' + $source.Length + ' lines=' + $lines.Length)

# Move the trailing batch sections into a new volume. Each "### 1.xx" section is one batch, so moving the last few
# keeps both volumes under the cap; the automatic splitter cannot do this because the batch sections are dense tables
# with no blank lines between them.
$cut = -1
for ($i = 0; $i -lt $lines.Length; $i++) {
    if ($lines[$i] -match '^###\s+1\.90\s') { $cut = $i; break }
}
if ($cut -lt 0) {
    for ($i = $lines.Length - 1; $i -ge 0; $i--) {
        if ($lines[$i] -match '^###\s') { $cut = $i; break }
    }
}
if ($cut -lt 0) { Write-Output 'no section boundary found'; exit 1 }
Write-Output ('cut_at_line=' + ($cut + 1) + ' ' + $lines[$cut].Trim())

$head = $lines[0..($cut - 1)]
$tail = $lines[$cut..($lines.Length - 1)]
$base = [System.IO.Path]::GetFileNameWithoutExtension($source.Name)
$newName = $base + '-卷02.md'
$newPath = Join-Path $source.DirectoryName $newName
if (Test-Path $newPath) { Write-Output ('target exists: ' + $newName); exit 1 }
$newHeader = @('# ' + $base + ' · 卷 2/2（人工续切）', '', '> 本卷为自动切分后仍超上限时的**人工续切卷**：批次小节是密集表格（行间无空行），自动切分无法在不破坏表格的前提下按字节切分，故把末尾批次小节移到本卷。', '')
[System.IO.File]::WriteAllText($newPath, ((($newHeader + $tail) -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText($source.FullName, (($head -join [char]10) + [char]10), (New-Object System.Text.UTF8Encoding($false)))
Write-Output ('new_volume=' + $newName + ' bytes=' + (Get-Item $newPath).Length)
Write-Output ('kept_volume=' + $source.Name + ' bytes=' + (Get-Item $source.FullName).Length)
