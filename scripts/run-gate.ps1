$env:JAVA_HOME = "D:\SoftWare\jdk\jdk-25.0.5.1+2"
# VsDevCmd 前置（linker 需要 MSVC 环境；verify-muse 内部 cargo 步骤依赖它）
$vsDev = "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat"
if (Test-Path $vsDev) {
  cmd /c "`"$vsDev`" -arch=amd64 -host_arch=amd64 && set" 2>&1 | ForEach-Object {
    if ($_ -match "^([^=]+)=(.*)$") { [Environment]::SetEnvironmentVariable($matches[1], $matches[2], "Process") }
  }
}
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$log = "D:\WorkSpace\hermitix-muse\artifacts\execution-logs\gate-$stamp.log"
& powershell -NoProfile -ExecutionPolicy Bypass -File "D:\WorkSpace\hermitix-muse\scripts\verify-muse.ps1" 2>&1 | Out-File $log -Encoding utf8
$code = $LASTEXITCODE
"done exit=$code log=$log"
exit $code