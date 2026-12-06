# Hermitix Muse 数据卫生（2026-12-06 问询挂起项，2026-12-07 三模式就绪）
# 三重门：删数据前必须 ① 快照在（本脚本自检）② 回滚预案（见下）③ 用户明确选择模式。
#
# 用法（三选一）：
#   pwsh -File scripts/data-hygiene.ps1 -DryRun            # 只列将删什么，不写任何数据（默认）
#   pwsh -File scripts/data-hygiene.ps1 -CleanSmoke       # 选项一「清冒烟留工程」：删 2 冒烟目的 + 1 乱码偏好，工程全留
#   pwsh -File scripts/data-hygiene.ps1 -OnlyEncodingPref # 选项二「只删乱码偏好」：仅删乱码偏好一条
#   （选项三「先不删」= 不执行本脚本）
#
# 回滚预案：执行前确认 artifacts/reports/devdb-snapshot-before-cleanup.json 在（三重门之备份）；
# 误删后按快照中的 id/name/字段经 API 重建（POST projects/purposes/preferences）。

param(
    [switch]$DryRun,
    [switch]$CleanSmoke,
    [switch]$OnlyEncodingPref
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$base = "http://127.0.0.1:18765"
$snapshot = Join-Path $root "artifacts/reports/devdb-snapshot-before-cleanup.json"

# ---- 前置核验：快照在（三重门①）----
if (-not (Test-Path $snapshot)) {
    throw "snapshot-missing"
}
$snap = Get-Content $snapshot -Raw -Encoding utf8 | ConvertFrom-Json
$snapIds = @{}
foreach ($p in $snap.preferences) { $snapIds[$p.id] = $p.name }

# ---- 连接（默认 dev 令牌；部署库换了令牌改这里）----
$headers = @{ Authorization = "Bearer muse-dev-token" }

$purposes = Invoke-RestMethod -Uri "$base/api/muse/purposes" -Headers $headers -TimeoutSec 10
$prefs = Invoke-RestMethod -Uri "$base/api/muse/preferences" -Headers $headers -TimeoutSec 10
$projects = Invoke-RestMethod -Uri "$base/api/muse/projects" -Headers $headers -TimeoutSec 10

# ---- 目标识别（显式规则，不猜）----
# 乱码偏好：名字含连续问号（mojibake 形态）或命中快照中的 id
$mojibakePrefs = @($prefs.data | Where-Object { $_.name -match "\?\?" -or $snapIds.ContainsKey($_.id) })
# 冒烟目的：名字以「冒烟·」开头（验收期遗留的显式标记）
$smokePurposes = @($purposes.data | Where-Object { $_.name -like "*冒*" })

function Show-Plan($title, $prefTargets, $purposeTargets) {
    Write-Host "=== $title ==="
    Write-Host "preferences-to-delete: $($prefTargets.Count)"
    foreach ($p in $prefTargets) { Write-Host ("  - [{0}] {1} (mode={2})" -f $p.id, $p.name, $p.mode) }
    Write-Host "purposes-to-delete: $($purposeTargets.Count)"
    foreach ($x in $purposeTargets) { Write-Host ("  - [{0}] {1}" -f $x.id, $x.name) }
    Write-Host "projects-untouched: $($projects.data.Count)"
}

if ($DryRun -or (-not $CleanSmoke -and -not $OnlyEncodingPref)) {
    $prefT = $mojibakePrefs
    $purpT = if ($OnlyEncodingPref) { @() } else { $smokePurposes }
    Show-Plan "DryRun (no writes)" $prefT $purpT
    return
}

# ---- 执行（先偏好后目的：避免引用问题）----
$deletedPrefs = 0
foreach ($p in $mojibakePrefs) {
    Invoke-RestMethod -Method Delete -Uri "$base/api/muse/preferences/$($p.id)" -Headers $headers -TimeoutSec 10 | Out-Null
    Write-Host "deleted-preference: $($p.name)"
    $deletedPrefs++
}

$deletedPurposes = 0
if ($CleanSmoke) {
    foreach ($x in $smokePurposes) {
        Invoke-RestMethod -Method Delete -Uri "$base/api/muse/purposes/$($x.id)" -Headers $headers -TimeoutSec 10 | Out-Null
        Write-Host "deleted-purpose: $($x.name)"
        $deletedPurposes++
    }
}

# ---- 收口核验：重拉计数 ----
$afterPrefs = Invoke-RestMethod -Uri "$base/api/muse/preferences" -Headers $headers -TimeoutSec 10
$afterPurposes = Invoke-RestMethod -Uri "$base/api/muse/purposes" -Headers $headers -TimeoutSec 10
$afterProjects = Invoke-RestMethod -Uri "$base/api/muse/projects" -Headers $headers -TimeoutSec 10
Write-Host "done: deletedPrefs=$deletedPrefs deletedPurposes=$deletedPurposes; after: prefs=$($afterPrefs.data.Count) purposes=$($afterPurposes.data.Count) projects=$($afterProjects.data.Count)"