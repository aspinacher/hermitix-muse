# 一键发版脚本：版本四处统一 → CHANGELOG 切段 → 门禁三连 → 提交/打 tag/推送 → G7 干净克隆复验 →
# 制品构建与 SHA-256 → Gitee Release 创建 + 制品附件上传 → 删旧 Release（只保留最新版策略）→ 制品冒烟。
# 用法：powershell -File scripts\release-muse.ps1 -Version 0.4.0
# 凭据：Gitee 私人令牌经环境变量 GITEE_TOKEN 或 -Token 传入，脚本不落盘、不入 Git。
# 干跑：-DryRun 执行本地全链（bump/门禁/制品/冒烟）但跳过 push、tag、Gitee API 与删旧。
param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Token = $env:GITEE_TOKEN,
    [string]$JavaHome = 'D:\SoftWare\jdk\jdk-25.0.5.1+2',
    [string]$Maven = 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd',
    [string]$ApiBase = 'https://gitee.com/api/v5',
    [switch]$SkipGates,
    [switch]$SkipG7,
    [switch]$SkipSmoke,
    [switch]$KeepOldReleases,
    [switch]$DryRun
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
# 本机 git safe.directory：仓库目录属主与当前用户 SID 不一致（dubious ownership）——所有 git 调用必须带（2026-12-07 干跑实测：漏带即整链死于第一步）
$GitSafe = @('-c', "safe.directory=$root")
$env:JAVA_HOME = $JavaHome
$Utf8NoBom = [System.Text.UTF8Encoding]::new($false)
$releaseStamp = (Get-Date).ToString('yyyy-MM-dd')
$tag = "v$Version"
$releaseDir = Join-Path $root "artifacts\release-$Version"
$logDir = Join-Path $releaseDir 'logs'
New-Item -ItemType Directory -Force -Path $releaseDir, $logDir | Out-Null
$summary = [ordered]@{ version = $Version; tag = $tag; dryRun = [bool]$DryRun; steps = @() }

function Write-Step {
    param([string]$Name, [string]$Status, [string]$Detail = '')
    $record = [ordered]@{ name = $Name; status = $Status; detail = $Detail; at = (Get-Date).ToUniversalTime().ToString('o') }
    $summary.steps += $record
    Write-Output ("[{0}] {1} {2}" -f $Name, $Status, $Detail)
}

# 文本元信息读写：改版本号/切段时保持原文件的 BOM 与行尾风格（pom/openapi/Cargo.toml 均为 LF 无 BOM，
# 旧实现一律写 CRLF → 版本四处 bump 会把整文件行尾改掉，产生与功能无关的巨大 diff）。
function Read-TextMeta {
    param([string]$Path)
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $hasBom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    $text = [System.Text.Encoding]::UTF8.GetString($bytes)
    if ($hasBom) { $text = $text.Substring(1) }
    $newline = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
    return @{ HasBom = $hasBom; Newline = $newline; Text = $text }
}

function Write-TextPreserve {
    param([string]$Path, [string]$Text, [bool]$HasBom, [string]$Newline)
    $normalized = ($Text -replace "`r`n", "`n") -replace "`n", $Newline
    $encoding = if ($HasBom) { [System.Text.UTF8Encoding]::new($true) } else { [System.Text.UTF8Encoding]::new($false) }
    [System.IO.File]::WriteAllText($Path, $normalized, $encoding)
}

function Assert-LastExit {
    param([string]$Name, [string]$Output = '')
    if ($LASTEXITCODE -ne 0) { throw "$Name 失败（exit=$LASTEXITCODE）$Output" }
}

# PS 5.1 坑：原生命令 stderr 经 2>&1 重定向会变成 ErrorRecord，ErrorActionPreference=Stop 时
# 首条 WARNING（如 mvn jansi/guava 噪声）即终止脚本。门禁/构建类调用统一局部降级 Continue，
# 以 $LASTEXITCODE 为准（与 verify-muse.ps1 同款模式），返回退出码。
function Invoke-NativeQuiet {
    param([string]$FilePath, [string[]]$ArgumentList, [string]$Label)
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        & $FilePath @ArgumentList 2>&1 | Out-Null
        $code = $LASTEXITCODE
        Write-Verbose ("[{0}] exit={1}" -f $Label, $code)
        return $code
    } finally {
        $ErrorActionPreference = $previous
    }
}

# ---- 0. 前置校验：版本格式 / 令牌 / 工作区干净 / 远端 slug ----
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "版本号必须是 x.y.z 形式：$Version" }
if (-not $DryRun -and [string]::IsNullOrWhiteSpace($Token)) { throw '缺少 Gitee 令牌：请设置环境变量 GITEE_TOKEN 或传 -Token（脚本不落盘凭据）' }
$gitStatus = & git @GitSafe -C $root status --porcelain
if ($LASTEXITCODE -ne 0) { throw 'git status 失败' }
if ($gitStatus) { throw "工作区不干净，发版前须提交全部变更：`n$($gitStatus -join "`n")" }
$remoteUrl = (& git @GitSafe -C $root remote get-url origin).Trim()
if ($remoteUrl -notmatch 'gitee\.com[:/]([^/]+)/([^/]+?)(?:\.git)?$') { throw "无法从 origin 解析 Gitee 仓库 slug：$remoteUrl" }
$slug = "{0}/{1}" -f $Matches[1], $Matches[2]
# 已发布判定改用远端标签（Gitee tag）为准：本地 CHANGELOG 文本会被干跑切段污染，不能当发布证据
$remoteTagLines = @(& git @GitSafe -C $root ls-remote --tags origin "refs/tags/v$Version" 2>$null)
if ($LASTEXITCODE -ne 0) { throw "查询远端标签失败（exit=$LASTEXITCODE）" }
if ($remoteTagLines.Count -gt 0) { throw "远端已存在标签 v$Version：该版本已发布，禁止重复发版（如需重发请改版本号）" }
Write-Step 'precheck' 'passed' "slug=$slug dryRun=$DryRun remoteTagAbsent=v$Version"

# ---- 1. 版本四处一致性校验 + 统一 bump ----
$versionFiles = @(
    @{ Path = Join-Path $root 'server\pom.xml';              Pattern = '^\s*<version>(\d+\.\d+\.\d+)</version>\s*$' },
    @{ Path = Join-Path $root 'contracts\muse-openapi.yaml'; Pattern = '^\s*version:\s*(\d+\.\d+\.\d+)\s*$' },
    @{ Path = Join-Path $root 'Cargo.toml';                  Pattern = '^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$' },
    @{ Path = Join-Path $root 'apps\desktop\Cargo.toml';     Pattern = '^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$' }
)
$oldVersions = @()
foreach ($file in $versionFiles) {
    $line = (Get-Content -LiteralPath $file.Path -Encoding UTF8 | Where-Object { $_ -match $file.Pattern } | Select-Object -First 1)
    if (-not $line) { throw "版本行未找到：$($file.Path)" }
    $oldVersions += $Matches[1]
}
$distinct = @($oldVersions | Select-Object -Unique)
if ($distinct.Count -ne 1) { throw "四处版本不一致（$($oldVersions -join ' / ')），先人工对齐再发版" }
$oldVersion = $distinct[0]
# 注：原「CHANGELOG 已存在 [版本] 段即视为已发布」的本地判定已移至步骤 0（远端 tag 为准）——
#     干跑会切段写盘，本地 CHANGELOG 文本不能作为发布证据（否则干跑一次就自锁，见 §211）。
$bumpPlanned = @()
foreach ($file in $versionFiles) {
    if ($oldVersion -eq $Version) { break }
    $meta = Read-TextMeta -Path $file.Path
    $lines = $meta.Text -split "`r`n|`n"
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match $file.Pattern) {
            $lines[$i] = $lines[$i] -replace [regex]::Escape($Matches[1]), $Version
            break
        }
    }
    $bumpPlanned += $file.Path
    if (-not $DryRun) {
        Write-TextPreserve -Path $file.Path -Text ($lines -join "`n") -HasBom $meta.HasBom -Newline $meta.Newline
    }
}
if ($oldVersion -ne $Version -and -not $DryRun) {
    $exit = Invoke-NativeQuiet -FilePath 'cargo' -ArgumentList @('check', '--quiet', '--manifest-path', (Join-Path $root 'Cargo.toml')) -Label 'cargo check root'
    if ($exit -ne 0) { throw "cargo check（root workspace，刷新 Cargo.lock）失败（exit=$exit）" }
    $exit = Invoke-NativeQuiet -FilePath 'cargo' -ArgumentList @('check', '--quiet', '--manifest-path', (Join-Path $root 'apps\desktop\Cargo.toml')) -Label 'cargo check desktop'
    if ($exit -ne 0) { throw "cargo check（desktop，刷新 Cargo.lock）失败（exit=$exit）" }
}
$bumpDetail = "$oldVersion -> $Version（pom / openapi / workspace Cargo.toml / desktop Cargo.toml + 双 Cargo.lock）"
if ($DryRun) { $bumpDetail += '；干跑：仅演算不写盘（工作区保持干净，可重复干跑）' }
Write-Step 'version-bump' 'passed' $bumpDetail

# ---- 2. CHANGELOG 切段：[未发布] -> [x.y.z] - 日期（幂等：目标段已存在则复用，不重复切）----
$changelogPath = Join-Path $root 'CHANGELOG.md'
$changelogMeta = Read-TextMeta -Path $changelogPath
$changelog = $changelogMeta.Text
$targetPattern = '(?s)## \[$([regex]::Escape($Version))\].*?(?=\n## |\z)'
$hasTarget = $changelog -match $targetPattern
$hasUnreleased = $changelog -match '(?m)^## \[未发布\]\s*$'
# CHANGELOG 可能已分层（规则22⑪）：根文件是**索引层**，实质段在分卷里。
# 根文件既无目标段也无 [未发布] 段时，去分卷目录找**承载段的文件**，并在该文件上切段/写回。
if (-not $hasTarget -and -not $hasUnreleased) {
    $volumeDir = Join-Path $root 'CHANGELOG-分卷'
    if (Test-Path -LiteralPath $volumeDir -PathType Container) {
        foreach ($candidate in (Get-ChildItem -LiteralPath $volumeDir -File -Filter '*.md' | Sort-Object Name)) {
            $candidateMeta = Read-TextMeta -Path $candidate.FullName
            $candidateText = $candidateMeta.Text
            if (($candidateText -match $targetPattern) -or ($candidateText -match '(?m)^## \[未发布\]\s*$')) {
                $changelogPath = $candidate.FullName
                $changelogMeta = $candidateMeta
                $changelog = $candidateText
                $hasTarget = $changelog -match $targetPattern
                $hasUnreleased = $changelog -match '(?m)^## \[未发布\]\s*$'
                Write-Step 'changelog-locate' 'passed' ("承载段的文件：" + (Split-Path -Leaf $changelogPath))
                break
            }
        }
    }
}
if ($hasTarget) {
    # 目标段已存在（上一轮干跑切段后已提交，或人工先行落段）：复用其正文，不再切段。
    $releaseBody = ([regex]::Match($changelog, $targetPattern).Value -split "`n" | Where-Object { $_ -notmatch '^## \[' }) -join "`n"
    Write-Step 'changelog-cut' 'passed' "[$Version] 段已存在，复用其正文（不重复切段）"
} elseif ($hasUnreleased) {
    $changelog = [regex]::Replace($changelog, '(?m)^## \[未发布\]\s*$', "## [$Version] - $releaseStamp", 'Multiline')
    $releaseBody = ([regex]::Match($changelog, $targetPattern).Value -split "`n" | Where-Object { $_ -notmatch '^## \[' }) -join "`n"
    if (-not $DryRun) {
        Write-TextPreserve -Path $changelogPath -Text $changelog -HasBom $changelogMeta.HasBom -Newline $changelogMeta.Newline
    }
    Write-Step 'changelog-cut' 'passed' "[$Version] - $releaseStamp（干跑：仅演算不写盘）"
} else {
    throw 'CHANGELOG 既无 [未发布] 段也无目标版本段，无法生成发布说明：请先补 [未发布] 段'
}

# ---- 3. 门禁三连（主工作区） ----
if ($SkipGates) {
    Write-Step 'gates' 'skipped' '-SkipGates'
} else {
    foreach ($gate in @(
        @{ Script = 'preflight-muse.ps1'; Args = @() },
        @{ Script = 'verify-muse.ps1';    Args = @() },
        @{ Script = 'e2e-muse.ps1';       Args = @('-OfflineOnly') }
    )) {
        $gateArgs = $gate.Args
        $gateLog = Join-Path $logDir $gate.Script
        $previous = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path (Join-Path $root 'scripts') $gate.Script) @gateArgs -JavaHome $JavaHome -Maven $Maven 2>&1 | Tee-Object -FilePath $gateLog | Out-Null
        $gateExit = $LASTEXITCODE
        $ErrorActionPreference = $previous
        if ($gateExit -ne 0) { throw "gate:$($gate.Script) 失败（exit=$gateExit），日志 $gateLog" }
        Write-Step "gate:$($gate.Script)" 'passed'
    }
}

# ---- 4. 提交 + 打 tag + 推送 ----
if ($DryRun) {
    Write-Step 'commit-tag-push' 'skipped' 'DryRun：跳过 commit/tag/push'
} else {
    # CHANGELOG 可能是分卷（承载段的文件不一定是根 CHANGELOG.md）⇒ 用 $changelogPath 实参，
    # 否则切段写在卷文件里却只 add 根文件 ⇒ 切段内容会丢在本地。
    & git @GitSafe -C $root add server/pom.xml contracts/muse-openapi.yaml Cargo.toml Cargo.lock apps/desktop/Cargo.toml apps/desktop/Cargo.lock $changelogPath
    Assert-LastExit 'git add'
    & git @GitSafe -C $root commit -m "chore(release): $Version"
    Assert-LastExit 'git commit'
    & git @GitSafe -C $root tag $tag
    Assert-LastExit 'git tag'
    & git @GitSafe -C $root push origin main
    Assert-LastExit 'git push main'
    & git @GitSafe -C $root push origin $tag
    Assert-LastExit 'git push tag'
    $commit = (& git @GitSafe -C $root rev-parse HEAD).Trim()
    $summary.commit = $commit
    Write-Step 'commit-tag-push' 'passed' "commit=$commit tag=$tag"
}

# ---- 5. G7 干净克隆复验 ----
if ($SkipG7 -or $DryRun) {
    Write-Step 'g7-clone-verify' 'skipped' ($(if ($DryRun) { 'DryRun' } else { '-SkipG7' }))
} else {
    $g7Dir = Join-Path ([System.IO.Path]::GetTempPath()) ("muse-g7-" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8))
    try {
        & git clone --quiet $remoteUrl $g7Dir
        Assert-LastExit 'g7:git clone'
        $exit = Invoke-NativeQuiet -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $g7Dir 'scripts\install-muse-devtools.ps1')) -Label 'g7:install-muse-devtools'
        if ($exit -ne 0) { throw "g7:install-muse-devtools 失败（exit=$exit）" }
        foreach ($gate in @(
            @{ Script = 'preflight-muse.ps1'; Args = @() },
            @{ Script = 'verify-muse.ps1';    Args = @() },
            @{ Script = 'e2e-muse.ps1';       Args = @('-OfflineOnly') }
        )) {
            $gateArgs = $gate.Args
            $g7Log = Join-Path $logDir ("g7-" + $gate.Script)
            $previous = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path (Join-Path $g7Dir 'scripts') $gate.Script) @gateArgs -JavaHome $JavaHome -Maven $Maven 2>&1 | Tee-Object -FilePath $g7Log | Out-Null
            $gateExit = $LASTEXITCODE
            $ErrorActionPreference = $previous
            if ($gateExit -ne 0) { throw "g7:gate:$($gate.Script) 失败（exit=$gateExit），日志 $g7Log" }
        }
        Write-Step 'g7-clone-verify' 'passed'
    } finally {
        if (Test-Path -LiteralPath $g7Dir) { Remove-Item -LiteralPath $g7Dir -Recurse -Force -Confirm:$false }
    }
}

# ---- 6. 制品构建 + SHA-256 ----
$jarSource = Join-Path $root 'server\target\hermitix-muse-server.jar'
$exeSource = Join-Path $root 'apps\desktop\target\debug\hermitix-muse-desktop.exe'
if (-not (Test-Path -LiteralPath $jarSource)) {
    $exit = Invoke-NativeQuiet -FilePath $Maven -ArgumentList @('-B', '-q', 'package') -Label 'mvn package'
    if ($exit -ne 0) { throw "mvn package 失败（exit=$exit）" }
}
if (-not (Test-Path -LiteralPath $exeSource)) {
    $exit = Invoke-NativeQuiet -FilePath 'cargo' -ArgumentList @('build', '--quiet', '--manifest-path', (Join-Path $root 'apps\desktop\Cargo.toml')) -Label 'cargo build desktop'
    if ($exit -ne 0) { throw "cargo build（desktop）失败（exit=$exit）" }
}
$jarArtifact = Join-Path $releaseDir "hermitix-muse-server-$Version-shaded.jar"
$exeArtifact = Join-Path $releaseDir "hermitix-muse-desktop-$Version.exe"
Copy-Item -LiteralPath $jarSource -Destination $jarArtifact -Force
Copy-Item -LiteralPath $exeSource -Destination $exeArtifact -Force
$jarSha = (Get-FileHash -LiteralPath $jarArtifact -Algorithm SHA256).Hash.ToLowerInvariant()
$exeSha = (Get-FileHash -LiteralPath $exeArtifact -Algorithm SHA256).Hash.ToLowerInvariant()
$summary.artifacts = @(
    [ordered]@{ name = (Split-Path $jarArtifact -Leaf); sha256 = $jarSha },
    [ordered]@{ name = (Split-Path $exeArtifact -Leaf); sha256 = $exeSha }
)
Write-Step 'artifacts' 'passed' "jar=$jarSha exe=$exeSha"

# ---- 7. Gitee Release 创建 + 制品附件 ----
$releaseUrl = $null
if ($DryRun) {
    Write-Step 'gitee-release' 'skipped' 'DryRun：跳过 Release 创建与附件上传'
} else {
    $releaseMd = "# $tag`n`n$releaseBody`n`n## 制品与校验`n`n| 制品 | SHA-256 |`n|---|---|`n| $(Split-Path $jarArtifact -Leaf) | ``$jarSha`` |`n| $(Split-Path $exeArtifact -Leaf) | ``$exeSha`` |`n"
    $payload = [ordered]@{
        tag_name = $tag
        name = $tag
        target_commitish = 'main'
        body = $releaseMd
        prerelease = $false
    } | ConvertTo-Json -Depth 4
    $bodyPath = Join-Path $releaseDir 'release-body.json'
    [System.IO.File]::WriteAllText($bodyPath, $payload, $Utf8NoBom)
    $curl = (Get-Command curl.exe -ErrorAction Stop).Source
    $raw = & $curl -s -X POST -H 'Content-Type: application/json' --data-binary "@$bodyPath" "$ApiBase/repos/$slug/releases?access_token=$Token"
    if ($LASTEXITCODE -ne 0) { throw "Gitee Release 创建失败（curl exit=$LASTEXITCODE）$raw" }
    $created = $raw | ConvertFrom-Json
    if (-not $created.id) { throw "Gitee Release 创建失败：$raw" }
    $releaseId = $created.id
    $releaseUrl = $created.html_url
    foreach ($artifact in @($jarArtifact, $exeArtifact)) {
        $raw = & $curl -s -X POST -F "access_token=$Token" -F "file=@$artifact" "$ApiBase/repos/$slug/releases/$releaseId/attach_files"
        if ($LASTEXITCODE -ne 0) { throw "附件上传失败：$artifact（exit=$LASTEXITCODE）$raw" }
    }
    $summary.release = [ordered]@{ id = $releaseId; url = $releaseUrl }
    Write-Step 'gitee-release' 'passed' "id=$releaseId url=$releaseUrl"

    # ---- 8. 删旧 Release（只保留最新版策略，2026-12-02 用户既定） ----
    if ($KeepOldReleases) {
        Write-Step 'delete-old-releases' 'skipped' '-KeepOldReleases'
    } else {
        $raw = & $curl -s "$ApiBase/repos/$slug/releases?access_token=$Token&page=1&per_page=100"
        if ($LASTEXITCODE -ne 0) { throw "旧 Release 列表获取失败（exit=$LASTEXITCODE）" }
        $existing = @($raw | ConvertFrom-Json)
        $deleted = @()
        foreach ($old in $existing) {
            if ($old.tag_name -ne $tag) {
                & $curl -s -X DELETE "$ApiBase/repos/$slug/releases/$($old.id)?access_token=$Token" | Out-Null
                if ($LASTEXITCODE -ne 0) { throw "旧 Release 删除失败：$($old.tag_name)（id=$($old.id)）" }
                $deleted += $old.tag_name
            }
        }
        $summary.deletedReleases = $deleted
        Write-Step 'delete-old-releases' 'passed' ($(if ($deleted.Count) { $deleted -join ', ' } else { '无历史 Release' }))
    }
}

# ---- 9. 制品冒烟：新 jar 独立实例（随机端口 + 内存库），health UP + bootstrap 非空后精确回收 ----
if ($SkipSmoke) {
    Write-Step 'smoke' 'skipped' '-SkipSmoke'
} else {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start(); $port = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port; $listener.Stop()
    $java = Join-Path $JavaHome 'bin\java.exe'
    $stdout = Join-Path $logDir 'smoke-server.stdout.log'
    $stderr = Join-Path $logDir 'smoke-server.stderr.log'
    $env:MUSE_PORT = [string]$port
    $env:MUSE_API_TOKEN = 'release-smoke-token'
    $env:MUSE_JDBC_URL = 'jdbc:h2:mem:musesmoke;MODE=MySQL;DB_CLOSE_DELAY=-1'
    $proc = Start-Process -FilePath $java -ArgumentList @('-jar', "`"$jarArtifact`"") -WorkingDirectory $releaseDir -WindowStyle Hidden -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    try {
        $healthy = $false
        foreach ($attempt in 1..30) {
            Start-Sleep -Seconds 2
            if ($proc.HasExited) { throw "冒烟服务端提前退出（exit=$($proc.ExitCode)），见 $stderr" }
            try {
                $health = Invoke-RestMethod -Uri "http://127.0.0.1:$port/health" -TimeoutSec 5
                if ($health.data.status -eq 'UP') { $healthy = $true; break }
            } catch {
                # 服务端未就绪：启动窗口内的连接失败属预期，继续轮询。
                $null = $_
            }
        }
        if (-not $healthy) { throw "冒烟 /health 未达 UP（端口 $port），见 $stderr" }
        $bootstrap = Invoke-RestMethod -Uri "http://127.0.0.1:$port/api/muse/bootstrap" -Headers @{ Authorization = 'Bearer release-smoke-token' } -TimeoutSec 15
        if (@($bootstrap.data.categories).Count -lt 1) { throw '冒烟 bootstrap 分类为空' }
        $smokeCategories = @($bootstrap.data.categories).Count
        $summary.smoke = [ordered]@{ status = 'UP'; categories = $smokeCategories; port = $port }
        Write-Step 'smoke' 'passed' "health=UP categories=$smokeCategories port=$port"
    } finally {
        if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -Confirm:$false }
    }
}

$summaryPath = Join-Path $releaseDir 'release-summary.json'
# Record how many gate steps this dry-run / release actually executed (source-derived, so the value is
# comparable with scripts/verify-muse.ps1 without depending on file timestamps). The archived copy of
# this summary is the release basis, and a basis that predates later gate changes must not be reused.
$gateSource = [System.IO.File]::ReadAllText((Join-Path $root 'scripts\verify-muse.ps1'))
$summary.gateSteps = @([regex]::Matches($gateSource, "Invoke-Step -Name '")).Count
$summary.gateStepsAt = (Get-Date).ToUniversalTime().ToString('o')
[System.IO.File]::WriteAllText($summaryPath, ($summary | ConvertTo-Json -Depth 6), $Utf8NoBom)
Write-Output ($summary | ConvertTo-Json -Depth 6)
if (-not $DryRun) {
    Write-Output "发版完成：$releaseUrl"
    Write-Output '提示：本脚本不动本地部署态进程；如需替换部署态，请另行重启服务端/桌面端到新制品。'
}
