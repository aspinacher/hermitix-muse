# security-audit.ps1 — cargo audit 分级门禁（2026-12-08 协同裁定）
# 判据：RUSTSEC advisory → exit 1 阻断并打 advisory id + 修复版；yanked/其他 → 警告不阻断。
# 网络边界：advisory DB 用本地缓存（~/.cargo/advisory-db，-n 不 fetch——GitHub 被墙）；
#       缓存由 `cargo audit update-db` 在可达网络时手动刷新。
# 防沉默成功：输出含 fetch 失败特征或 RUSTSEC id 提取为空且扫描未真正执行时 → FAIL。
param()
$ErrorActionPreference = "Continue"
$raw = & cargo audit -n 2>&1 | Out-String
$exit = $LASTEXITCODE
# ① fetch 失败特征 → fail closed（没扫描就没有结论）
if ($raw -match "couldn\u0027t fetch advisory database" -or $raw -match "failed to prepare fetch") {
    Write-Host "security-audit FAIL: advisory DB fetch 失败（缓存不可用）——修复网络或 update-db 后重试" 
    exit 1
}
# ② RUSTSEC advisory 提取（id + 修复版）
$pairs = [regex]::Matches($raw, 'ID:\s+(RUSTSEC-\d{4}-\d+)' + '[\s\S]*?Solution:\s*([^\r\n]+)')
$ids = @()
foreach ($p in $pairs) { $ids += ($p.Groups[1].Value + " | 修复版" + $p.Groups[2].Value) }
$ids = $ids | Select-Object -Unique
$yanked = ([regex]::Matches($raw, 'Warning:\s+yanked')).Count
# ③ 扫描未执行特征（Scanning 字样缺失且非正常结论）→ fail closed
if (-not $raw -match "Scanning Cargo.lock") {
    Write-Host "security-audit FAIL: 扫描未真正执行（输出缺少 Scanning 标记，exit=$exit）"
    exit 1
}
if ($ids.Count -gt 0) {
    Write-Host ("security-audit FAIL: {0} 个 RUSTSEC advisory（阻断）:" -f $ids.Count)
    $ids | ForEach-Object { Write-Host ("  " + $_) }
    exit 1
}
Write-Host ("security-audit PASS: 0 RUSTSEC advisory；yanked 警告 {0} 条（不阻断）" -f $yanked)
exit 0