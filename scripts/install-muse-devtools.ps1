param([string]$Version = '1.24.0')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$moduleRoot = Join-Path $root 'tools\modules'
$downloadRoot = Join-Path $root 'tools\downloads'
$logRoot = Join-Path $root 'artifacts\execution-logs'
$destination = Join-Path $moduleRoot "PSScriptAnalyzer\$Version"
New-Item -ItemType Directory -Force -Path $moduleRoot, $downloadRoot, $logRoot, $destination | Out-Null
[System.Net.ServicePointManager]::SecurityProtocol = [System.Net.SecurityProtocolType]::Tls12
$uri = "https://www.powershellgallery.com/api/v2/package/PSScriptAnalyzer/$Version"
$package = Join-Path $downloadRoot "PSScriptAnalyzer.$Version.nupkg"
$zip = Join-Path $downloadRoot "PSScriptAnalyzer.$Version.zip"
Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $package -TimeoutSec 120
Copy-Item -LiteralPath $package -Destination $zip -Force
Expand-Archive -LiteralPath $zip -DestinationPath $destination -Force
$manifest = Join-Path $destination 'PSScriptAnalyzer.psd1'
if (-not (Test-Path -LiteralPath $manifest -PathType Leaf)) { throw "Analyzer manifest missing: $manifest" }
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $package).Hash.ToLowerInvariant()
$result = [ordered]@{ status = 'passed'; name = 'PSScriptAnalyzer'; version = $Version; manifest = $manifest; packageSha256 = $hash; source = $uri } | ConvertTo-Json
$result | Out-File -LiteralPath (Join-Path $logRoot 'devtools-install.json') -Encoding utf8
Write-Output $result

# 可选：pre-push hook（推送前自动跑六步门禁，约 45s；--no-verify 可跳过）
Write-Host "→ 安装 pre-push hook..."
$hookSrc = Join-Path $PSScriptRoot "pre-push-hook.sh"
# 仓库根用 git 自己的答案，不靠目录层级假设：旧的 Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
# 多退了一层，在干净克隆里会把 hook 装到 <克隆目录的上一级>/.git/hooks（= 找不到路径 ⇒ 安装失败）。
$repoRoot = ''
$gitRootOutput = & git -c 'safe.directory=*' -C $PSScriptRoot rev-parse --show-toplevel 2>$null
if ($LASTEXITCODE -eq 0 -and $gitRootOutput) { $repoRoot = ($gitRootOutput | Select-Object -First 1).Trim() }
if ([string]::IsNullOrWhiteSpace($repoRoot)) { $repoRoot = (Split-Path -Parent $PSScriptRoot) }
$hookDir = Join-Path $repoRoot '.git\hooks'
$hookDst = Join-Path $hookDir 'pre-push'
if (Test-Path $hookSrc) {
  New-Item -ItemType Directory -Force -Path $hookDir | Out-Null
  Copy-Item $hookSrc $hookDst -Force
  Write-Host "  hook 已安装到 $hookDst"
} else {
  Write-Host "  hook 源不存在（$hookSrc），跳过"
}