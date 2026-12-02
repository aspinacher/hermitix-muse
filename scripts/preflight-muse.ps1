param(
    [string]$JavaHome = 'C:\Users\aspinacher\.jdks\jdk-25.0.5+8',
    [string]$Maven = 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$moduleRoot = Join-Path $root 'tools\modules'
$env:PSModulePath = "$moduleRoot;$env:PSModulePath"
$java = Join-Path $JavaHome 'bin\java.exe'
$scripts = @(
    (Join-Path $PSScriptRoot 'preflight-muse.ps1'),
    (Join-Path $PSScriptRoot 'verify-muse.ps1'),
    (Join-Path $PSScriptRoot 'e2e-muse.ps1'),
    (Join-Path $PSScriptRoot 'release-muse.ps1')
)
$missing = @()
foreach ($path in @($java, $Maven) + $scripts) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { $missing += $path }
}
foreach ($name in @('cargo', 'rustc')) {
    if ($null -eq (Get-Command $name -ErrorAction SilentlyContinue)) { $missing += $name }
}
$analyzer = Get-Module -ListAvailable -Name PSScriptAnalyzer | Select-Object -First 1
if ($null -eq $analyzer) { $missing += 'PSScriptAnalyzer' }
if ($missing.Count -gt 0) {
    $failure = @{ status = 'failed'; missing = $missing } | ConvertTo-Json -Depth 4
    Write-Output $failure
    throw "Preflight failed: $($missing -join ', ')"
}
$diagnostics = @($scripts | ForEach-Object { Invoke-ScriptAnalyzer -Path $_ -Severity Error, Warning })
if ($diagnostics.Count -gt 0) {
    $diagnostics | Format-Table -AutoSize | Out-String | Write-Output
    throw "Script analysis found $($diagnostics.Count) diagnostics"
}
$previousErrorAction = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$javaVersion = (& $java -version 2>&1 | Out-String).Trim()
$javaExitCode = $LASTEXITCODE
$ErrorActionPreference = $previousErrorAction
if ($javaExitCode -ne 0) { throw 'java -version failed' }
$cargoVersion = (& cargo --version 2>&1 | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'cargo --version failed' }
$report = [ordered]@{
    status = 'passed'
    root = $root
    java = $java
    javaVersion = $javaVersion
    maven = $Maven
    cargoVersion = $cargoVersion
    scriptAnalyzerVersion = $analyzer.Version.ToString()
    scripts = $scripts
    checkedAt = (Get-Date).ToUniversalTime().ToString('o')
}
$json = $report | ConvertTo-Json -Depth 5
Write-Output $json
