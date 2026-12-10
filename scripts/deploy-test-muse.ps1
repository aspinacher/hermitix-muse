# Hermitix Muse 远程部署测试本机驱动（目标机由 MUSE_DEV_HOST 指定；默认 192.0.2.10 是 RFC 5737 保留段占位，需按你自己的测试机设置）
# 用法：pwsh -File scripts/deploy-test-muse.ps1
# 前置：jar 已打包（server/target/hermitix-muse-server.jar）；测试机 ssh 免密可达。
$ErrorActionPreference = "Continue"   # ssh 的 stderr（连接超时文本）不视为终止错误，由 ExitCode 判定
$root = Split-Path -Parent $PSScriptRoot
$jar = Join-Path $root "server/target/hermitix-muse-server.jar"
if (-not (Test-Path -LiteralPath $jar -PathType Leaf)) { throw "缺少 jar：$jar（先打包）" }
$reportDir = Join-Path $root "artifacts/reports"
New-Item -ItemType Directory -Force -Path $reportDir | Out-Null

$target = "root@$env:MUSE_DEV_HOST"; if ([string]::IsNullOrWhiteSpace($env:MUSE_DEV_HOST)) { $target = "root@192.0.2.10" }
Write-Host "→ 探测测试机连通性"
$probe = & ssh -o BatchMode=yes -o ConnectTimeout=8 $target "echo OK; docker version" 2>&1
if ($LASTEXITCODE -ne 0) {
    $stamp = Get-Date -Format "yyyy-MM-dd HH:mm"
    $body = @"
# 远程部署测试阻塞报告（$stamp）

- 目标：$target（dev01，硬规则 #11 测试机）
- 现象：ssh BatchMode 探测失败（$($probe -join " ")）
- 历史：2026-12-05 18:20 起即不可达（跨会话记录，见交接 §82）

## 恢复后动作（一条命令收全部挂起项）

    pwsh -File scripts/deploy-test-muse.ps1

流程：探测可达 → ssh mkdir → scp jar → scp 脚本 → 远端 bash 执行（Docker 起服务 → health/接口验证 → JSON 报告）→ 报告落盘 artifacts/reports/。
"@
    $path = Join-Path $reportDir "remote-deploy-blocked.md"
    $body | Out-File -FilePath $path -Encoding utf8
    Write-Host "✘ 测试机不可达，阻塞报告已写：$path"
    exit 2
}
Write-Host "→ 测试机可达"

Write-Host "→ 上传 jar 到 /data/muse"
& ssh $target "mkdir -p /data/muse"
& scp -q $jar ($target + ":/data/muse/hermitix-muse-server.jar")
if ($LASTEXITCODE -ne 0) { throw "scp 上传失败" }

Write-Host "→ 远端执行部署测试"
$script = Join-Path $PSScriptRoot "deploy-test-muse.sh"
& scp -q $script ($target + ":/tmp/deploy-test-muse.sh")
if ($LASTEXITCODE -ne 0) { throw "scp 脚本失败" }
$report = & ssh $target "bash /tmp/deploy-test-muse.sh"
# scp 传脚本再远端执行：PowerShell 管道会把 UTF-8 脚本的中文冲掉，bash 收到乱码行会中途静默死
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$reportPath = Join-Path $reportDir "remote-deploy-test-$stamp.json"
$report | Out-File -FilePath $reportPath -Encoding utf8
Write-Host "→ 报告已落盘：$reportPath"
Write-Host $report
# 收口：测试容器清理（通过即清——dev01 只留共用原型容器 proto-hub；失败则保留供诊断并在报告注明）。
if ($report -match '"status":s*"passed"') {
    & ssh $target "docker rm -f muse-deploy-test" | Out-Null
    Write-Host "→ 已清理测试容器 muse-deploy-test（dev01 仅留 proto-hub）"
    Write-Host "✔ 远程部署测试通过"; exit 0
}
Write-Host "✘ 远程部署测试未通过（见报告）；测试容器保留在 dev01 供诊断，修复后重跑即自动覆盖"; exit 1
