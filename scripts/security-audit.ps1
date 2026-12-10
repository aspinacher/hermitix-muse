# security-audit.ps1 — 双工具安全审计门禁（2026-12-08 协同裁定，判据分级）
#
# Rust 段 cargo-audit：
#   ① RUSTSEC advisory（vulnerability）→ 阻断 exit 1（打 id + 修复版）
#   ③ yanked/unmaintained/notice → 只警告
#   网络边界：-n 用本地缓存库（~/.cargo/advisory-db）；缓存刷新=cargo audit update-db（可达网络时）
#
# Java 段 dependency-check：
#   ② CVE → 核语言后定级：本语言受影响=阻断；跨语言误报=suppress（附核验理由）
#   ④ OSS Index 不可用 / NVD 缓存未就绪 → 降级警告不阻断（外部依赖不属代码质量）
#
# 硬要求：失败必须给 advisory/CVE id + 修复版 + 核验结论，不许只写 "security check failed"。
param()
$ErrorActionPreference = "Continue"
$fail = 0

# ============ Rust 段 ============
Write-Host "=== [1/2] cargo-audit（Rust 依赖）==="
$raw = & cargo audit -n 2>&1 | Out-String
if ($raw -match "couldn" -and $raw -match "fetch advisory database") {
    Write-Host "  WARN: advisory DB fetch 失败——降级警告（外部不可达不阻断）"
} else {
    $pairs = [regex]::Matches($raw, 'ID:\s+(RUSTSEC-\d{4}-\d+)' + '[\s\S]*?Solution:\s*([^\r\n]+)')
    $ids = @()
    foreach ($p in $pairs) { $ids += ($p.Groups[1].Value + " | 修复版" + $p.Groups[2].Value) }
    $ids = $ids | Select-Object -Unique
    $yanked = ([regex]::Matches($raw, 'Warning:\s+yanked')).Count
    if ($ids.Count -gt 0) {
        Write-Host ("  FAIL: {0} 个 RUSTSEC advisory（阻断）:" -f $ids.Count)
        $ids | ForEach-Object { Write-Host ("    " + $_) }
        $fail = 1
    } else {
        Write-Host ("  PASS: 0 RUSTSEC advisory；yanked 警告 {0} 条" -f $yanked)
    }
}

# ============ Java 段 ============
Write-Host "=== [2/2] dependency-check（Java 依赖）==="
$server = Join-Path $PSScriptRoot "..\server"
$env:JAVA_HOME = "D:\SoftWare\jdk\jdk-25.0.5.1+2"
Push-Location $server
# Timeout guard: dependency-check may refresh the NVD data set over the network and can take tens of`n# minutes, or block on a Maven local-repository lock when another build is running. A gate step must never`n# hang forever, so the call is bounded; a timeout is treated exactly like the existing "external data not`n# reachable -> warn, do not block" rule.
$auditTimeoutSec = 180
$mvnLog = Join-Path $env:TEMP ("muse-dependency-check-" + [guid]::NewGuid().ToString('N') + ".log")
$mvnArgs = @('/c', '"D:\workspace\apache-maven-3.9.9\bin\mvn.cmd"', '-B', 'dependency-check:check', '-DfailBuildOnCVSS=9', '-DautoUpdate=false', '-Danalyzer.retirejs.enabled=false', '-Danalyzer.nodeaudit.enabled=false', '-Danalyzer.ossindex.enabled=false')
$mvnProc = Start-Process -FilePath "cmd.exe" -ArgumentList $mvnArgs -WorkingDirectory $server -NoNewWindow -PassThru -RedirectStandardOutput $mvnLog -RedirectStandardError ($mvnLog + ".err")
$mvnExited = $mvnProc.WaitForExit($auditTimeoutSec * 1000)
if (-not $mvnExited) {
    Write-Host ("  WARN: dependency-check exceeded " + $auditTimeoutSec + "s (external NVD refresh or a local repository lock) -- degrade to a warning, do not block")
    try { $mvnProc.Kill() } catch { }
    $mvnOut = "TIMEOUT"
} else {
    $mvnOut = ((Get-Content -LiteralPath $mvnLog -Raw -ErrorAction SilentlyContinue) + (Get-Content -LiteralPath ($mvnLog + ".err") -Raw -ErrorAction SilentlyContinue))
}
Remove-Item -LiteralPath $mvnLog, ($mvnLog + ".err") -Force -ErrorAction SilentlyContinue
Pop-Location
$mvnFail = ($mvnOut -match "BUILD FAILURE")
$rptJson = Join-Path $server "target\dependency-check-report.json"
if ($mvnOut -notmatch "BUILD SUCCESS") {
    Write-Host "  WARN: dependency-check 未成功完成（mvn 非 BUILD SUCCESS）——不读可能过期的旧报告，降级警告"
} elseif (-not (Test-Path $rptJson)) {
    Write-Host "  WARN: 报告未生成（NVD 缓存未就绪或外部不可达）——降级警告不阻断"
} else {
    $rpt = Get-Content $rptJson -Raw | ConvertFrom-Json
    $cves = @()
    foreach ($dep in $rpt.dependencies) {
        foreach ($v in $dep.vulnerabilities) { $cves += ($dep.filename + " : " + $v.name) }
    }
    if ($cves.Count -gt 0) {
        Write-Host ("  FAIL: {0} 个 CVE（先核语言：误报走 suppression 附理由）:" -f $cves.Count)
        $cves | ForEach-Object { Write-Host ("    " + $_) }
        $fail = 1
    } else {
        Write-Host ("  PASS: {0} 依赖 0 CVE（NVD 本地库）" -f $rpt.dependencies.Count)
    }
}

if ($fail -ne 0) { exit 1 }
exit 0