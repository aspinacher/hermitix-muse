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
