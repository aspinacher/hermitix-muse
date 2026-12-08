# 门禁入口（pre-push hook 调用）：设置 MSVC/JAVA 环境 → 跑 verify-muse 全链 → 落盘日志并透传退出码。
# 路径全部由 $PSScriptRoot 推导：写死绝对路径会让干净克隆（G7 复验）跑到本机原工作区上，门禁结论失真（2026-12-08 修）。
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$env:JAVA_HOME = "D:\SoftWare\jdk\jdk-25.0.5.1+2"
# VsDevCmd 前置（linker 需要 MSVC 环境；verify-muse 内部 cargo 步骤依赖它）
$vsDev = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat"
if (Test-Path $vsDev) {
  cmd /c "`"$vsDev`" -arch=amd64 -host_arch=amd64 && set" 2>&1 | ForEach-Object {
    if ($_ -match "^([^=]+)=(.*)$") { [Environment]::SetEnvironmentVariable($matches[1], $matches[2], "Process") }
  }
}
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$logDir = Join-Path $root 'artifacts\execution-logs'
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$log = Join-Path $logDir "gate-$stamp.log"
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'verify-muse.ps1') 2>&1 | Out-File $log -Encoding utf8
$code = $LASTEXITCODE
"done exit=$code log=$log"
exit $code