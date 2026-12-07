#!/usr/bin/env pwsh
# check-lf.ps1 — Rust 源文件行尾与 BOM 机检（文本手术 SOP 的机检兜底，2026-12-07 立）
#
# 背景：「行尾 \r 混入 doc-comment」六次复发 + BOM 使头部定位失败——靠记住不可靠，
# 改为机检兜底：任何 .rs 文件出现「裸 \r（非 CRLF）」或「中段 BOM」即 FAIL。
#
# 用法：pwsh -File scripts/check-lf.ps1 [-Src apps/desktop/src]
# 返回：exit 0 = 全部干净；exit 1 = 有违规（列出文件与行号）。
# 需要：pwsh 7+（用了 [System.IO.File]::ReadAllBytes 与 -band 位运算，PS5.1 未测——
#       环境不对会让解析报错指向别处，先核执行引擎再判脚本缺陷）。

param([string]$Src = "apps/desktop/src")

$ErrorActionPreference = "Stop"
$fail = 0
Get-ChildItem "$Src/*.rs" | ForEach-Object {
    $path = $_.FullName
    $bytes = [System.IO.File]::ReadAllBytes($path)
    # ① BOM 只允许在文件头（0,1,2 位），出现在其他位置即违规
    for ($i = 3; $i -lt $bytes.Length - 2; $i++) {
        if ($bytes[$i] -eq 0xEF -and $bytes[$i+1] -eq 0xBB -and $bytes[$i+2] -eq 0xBF) {
            Write-Host ("FAIL: mid-file BOM at byte {0} in {1}" -f $i, $_.Name)
            $fail = 1
        }
    }
    # ② 裸 CR（0x0D 后非 0x0A）= 行尾混入（字节级扫描）
    for ($i = 0; $i -lt $bytes.Length; $i++) {
        if ($bytes[$i] -eq 0x0D -and ($i + 1 -ge $bytes.Length -or $bytes[$i+1] -ne 0x0A)) {
            Write-Host ("FAIL: bare CR at byte {0} in {1}" -f $i, $_.Name)
            $fail = 1
            break
        }
    }
}
if ($fail -eq 0) { Write-Host "LF/BOM check: all clean" }
exit $fail
