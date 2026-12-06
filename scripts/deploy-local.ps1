# Hermitix Muse 本地部署（防 jar 热替换损坏，修 §85 事故的固化）
# 用法：pwsh -File scripts/deploy-local.ps1 [-RollbackJar <artifacts/deploy/xxx.jar>]
# 流程：target jar 暂存到 artifacts/deploy/（带时间戳）→ 停 18765 旧实例 → 从暂存副本起服务 → health 复验。
# 要点：运行中的服务永远从暂存副本加载——target/ 的 jar 可被门禁 mvn package 任意重建而不影响它。
# 注意：PowerShell 变量大小写不敏感——$Jar 与 $jar 是同一个变量，命名必须互撞（本脚本曾因此静默跳过暂存）。
param(
    [string]$RollbackJar = ""   # 回退部署：指定 artifacts/deploy/ 下更早的暂存副本（不给则从 target 暂存当前构建）
)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$targetJar = Join-Path $root "server/target/hermitix-muse-server.jar"
if (-not (Test-Path -LiteralPath $targetJar -PathType Leaf)) { throw "缺少 jar：$targetJar（先跑 verify-muse.ps1 或 mvn package）" }

$deployDir = Join-Path $root "artifacts/deploy"
New-Item -ItemType Directory -Force -Path $deployDir | Out-Null
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
if ($RollbackJar -ne "") {
    $runJar = $RollbackJar
    if (-not (Test-Path -LiteralPath $runJar -PathType Leaf)) { throw "指定的 jar 不存在：$runJar" }
    Write-Host "→ 回退模式：使用指定 jar（不重新暂存）：$runJar"
} else {
    $stampedJar = Join-Path $deployDir "hermitix-muse-server-$stamp.jar"
    Copy-Item -LiteralPath $targetJar -Destination $stampedJar -Force
    $runJar = $stampedJar
    Write-Host "→ 暂存副本：$runJar"
}

Write-Host "→ 停止 18765 旧实例（如有）"
$listeners = Get-NetTCPConnection -LocalPort 18765 -State Listen -ErrorAction SilentlyContinue
foreach ($conn in $listeners) {
    $owner = Get-Process -Id $conn.OwningProcess -ErrorAction SilentlyContinue
    if ($owner -and $owner.ProcessName -eq "java") { Stop-Process -Id $owner.Id -Force; Write-Host "  已停 pid=$($owner.Id)" }
}
Start-Sleep -Seconds 2

Write-Host "→ 从暂存副本启动服务：$runJar"
$logDir = Join-Path $root "artifacts/execution-logs"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$p = Start-Process -PassThru -FilePath "D:\SoftWare\jdk\jdk-25.0.5.1+2\bin\java.exe" `
    -WorkingDirectory (Join-Path $root "server") `
    -ArgumentList "-jar", $runJar `
    -RedirectStandardOutput (Join-Path $logDir "server-deploy.out.log") `
    -RedirectStandardError (Join-Path $logDir "server-deploy.err.log")
$ready = $false
foreach ($i in 1..30) {
    if ($p.HasExited) { throw "服务启动即退出（code=$($p.ExitCode)）" }
    try {
        $h = Invoke-WebRequest -Uri "http://127.0.0.1:18765/health" -TimeoutSec 3 -UseBasicParsing
        if ($h.StatusCode -eq 200) { $ready = $true; break }
    } catch { Start-Sleep -Seconds 2 }
}
if (-not $ready) { throw "60s 内未就绪" }
Write-Host "→ 健康检查通过（pid=$($p.Id)，来源=$runJar）"
Write-Host "✔ 本地部署完成：服务从暂存副本运行，target jar 可安全重建"
exit 0
