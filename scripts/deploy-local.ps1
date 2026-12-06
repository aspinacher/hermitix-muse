# Hermitix Muse 本地部署（防 jar 热替换损坏，修 §85 事故的固化）
# 用法：pwsh -File scripts/deploy-local.ps1 [-FreshDb]
# 流程：target jar 暂存到 artifacts/deploy/（带时间戳）→ 停 18765 旧实例 → 从暂存副本起服务 → health 复验。
# 要点：运行中的服务永远从暂存副本加载——target/ 的 jar 可被门禁 mvn package 任意重建而不影响它。
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$jar = Join-Path $root "server/target/hermitix-muse-server.jar"
if (-not (Test-Path -LiteralPath $jar -PathType Leaf)) { throw "缺少 jar：$jar（先跑 verify-muse.ps1 或 mvn package）" }

$deployDir = Join-Path $root "artifacts/deploy"
New-Item -ItemType Directory -Force -Path $deployDir | Out-Null
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$staged = Join-Path $deployDir "hermitix-muse-server-$stamp.jar"
Copy-Item -LiteralPath $jar -Destination $staged -Force
Write-Host "→ 暂存副本：$staged"

Write-Host "→ 停止 18765 旧实例（如有）"
$listeners = Get-NetTCPConnection -LocalPort 18765 -State Listen -ErrorAction SilentlyContinue
foreach ($conn in $listeners) {
    $owner = Get-Process -Id $conn.OwningProcess -ErrorAction SilentlyContinue
    if ($owner -and $owner.ProcessName -eq "java") { Stop-Process -Id $owner.Id -Force; Write-Host "  已停 pid=$($owner.Id)" }
}
Start-Sleep -Seconds 2

Write-Host "→ 从暂存副本启动服务"
$logDir = Join-Path $root "artifacts/execution-logs"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$p = Start-Process -PassThru -FilePath "D:\SoftWare\jdk\jdk-25.0.5.1+2\bin\java.exe" `
    -ArgumentList "-jar", $staged `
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
Write-Host "→ 健康检查通过（pid=$($p.Id)，来源=$staged）"
Write-Host "✔ 本地部署完成：服务从暂存副本运行，target jar 可安全重建"
exit 0
