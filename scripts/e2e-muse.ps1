param(
    [string]$JavaHome = 'C:\Users\aspinacher\.jdks\jdk-25.0.5+8',
    [switch]$OfflineOnly
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$jar = Join-Path $root 'server\target\hermitix-muse-server.jar'
if (-not (Test-Path -LiteralPath $jar -PathType Leaf)) { throw "Missing packaged jar: $jar" }
$artifactRoot = Join-Path $root 'artifacts'
$logRoot = Join-Path $artifactRoot 'execution-logs'
$reportRoot = Join-Path $artifactRoot 'reports'
New-Item -ItemType Directory -Force -Path $logRoot, $reportRoot | Out-Null
$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port
$listener.Stop()
$java = Join-Path $JavaHome 'bin\java.exe'
$stdout = Join-Path $logRoot 'e2e-server.stdout.log'
$stderr = Join-Path $logRoot 'e2e-server.stderr.log'
$env:MUSE_PORT = [string]$port
$env:MUSE_API_TOKEN = 'e2e-token'
$env:MUSE_JDBC_URL = 'jdbc:h2:mem:musee2e;MODE=MySQL;DB_CLOSE_DELAY=-1'
$process = $null
$startedAt = (Get-Date).ToUniversalTime()
function Invoke-Api {
    param([string]$Method = 'GET', [string]$Path, [string]$Body)
    $params = @{
        Method = $Method
        Uri = "http://127.0.0.1:$port$Path"
        Headers = @{ Authorization = 'Bearer e2e-token' }
        TimeoutSec = 25
    }
    if (-not [string]::IsNullOrEmpty($Body)) {
        $params.ContentType = 'application/json; charset=utf-8'
        $params.Body = $Body
    }
    return Invoke-RestMethod @params
}
try {
    $process = Start-Process -FilePath $java -ArgumentList @('-jar', $jar) -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    $ready = $false
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        if ($process.HasExited) { throw "Server exited early with code $($process.ExitCode)" }
        try {
            $health = Invoke-RestMethod -Uri "http://127.0.0.1:$port/health" -TimeoutSec 2
            if ($health.data.status -eq 'UP') { $ready = $true; break }
        } catch {
            Start-Sleep -Milliseconds 500
        }
    }
    if (-not $ready) { throw 'Server did not become healthy within the deadline' }
    $categories = Invoke-Api -Path '/api/muse/categories'
    if ($categories.data.Count -ne 12) { throw 'Expected 12 categories' }
    $bootstrap = Invoke-Api -Path '/api/muse/bootstrap'
    if ($bootstrap.data.categories.Count -ne 12) { throw 'Bootstrap expected 12 categories' }
    if ($bootstrap.data.settings.'draw.count.max' -ne 20) { throw 'Bootstrap draw.count.max expected 20' }
    if ($bootstrap.data.settings.'draw.categories.max' -ne 8) { throw 'Bootstrap draw.categories.max expected 8' }
    if ($bootstrap.data.settings.PSObject.Properties.Name.Count -ne 41) { throw "Bootstrap settings expected 41 keys (V13 组合 5 键 + V14 导入上限 1 键), got $($bootstrap.data.settings.PSObject.Properties.Name.Count)" }
    $shortBuiltins = @($bootstrap.data.categories | Where-Object { $_.builtinCount -lt 20 })
    if ($shortBuiltins.Count -gt 0) { throw "Categories with fewer than 20 builtin materials: $($shortBuiltins.id -join ',')" }
    $fictionCategories = @($bootstrap.data.categories | Where-Object { $_.contentKind -eq 'fiction' })
    if ($fictionCategories.Count -ne 7) { throw "Expected 7 fiction categories (character,weapon,prop,clothing,world,faction,event), got $($fictionCategories.Count)" }
    $realCategories = @($bootstrap.data.categories | Where-Object { $_.contentKind -eq 'real' })
    if ($realCategories.Count -ne 5) { throw "Expected 5 real categories (historical-figure,plant,animal,attraction,landmark), got $($realCategories.Count)" }
    $payload = @{ categories = @('character', 'weapon', 'world'); count = 3; format = 'json'; online = $false; seed = 20261123 } | ConvertTo-Json -Compress
    $first = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $payload
    $second = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $payload
    $left = $first.data.groups | ConvertTo-Json -Depth 20 -Compress
    $right = $second.data.groups | ConvertTo-Json -Depth 20 -Compress
    if ($left -ne $right) { throw 'Seeded results differ' }
    if ($first.data.groups.Count -ne 3) { throw 'Expected 3 groups' }
    $characterItems = @($first.data.groups | ForEach-Object { $_.items } | Where-Object { $_.category -eq 'character' })
    if ($characterItems.Count -eq 0) { throw 'Expected character items in the seeded draw' }
    foreach ($item in $characterItems) {
        # V6 单维度词条：name =「实体名 维度」，复合档案列一律为空。
        $nameParts = $item.name -split ' '
        if ($nameParts.Count -ne 2 -or $nameParts[0] -notmatch '^[\u4e00-\u9fa5]{2,4}$') {
            throw "Character term must be 'entity dimension': $($item.name)"
        }
        if ($nameParts[1] -notmatch '^(命名|外观|性格|背景|能力|习惯|关系|身份|表字|别号|本名|标签·.+)') {
            throw "Character term has unknown dimension: $($item.name)"
        }
        foreach ($field in @('appearance', 'personality', 'background', 'abilities', 'habits', 'relations')) {
            if (-not [string]::IsNullOrWhiteSpace($item.$field)) {
                throw "V6 term must not carry composite archive: $field on $($item.id)"
            }
        }
    }
    $twentyPayload = @{ categories = @('character'); count = 20; format = 'json'; online = $false; seed = 777 } | ConvertTo-Json -Compress
    $twentyFirst = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $twentyPayload
    $twentySecond = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $twentyPayload
    if ($twentyFirst.data.groups.Count -ne 20) { throw 'Expected 20 offline rounds from one category' }
    $twentyLeft = $twentyFirst.data.groups | ConvertTo-Json -Depth 20 -Compress
    $twentyRight = $twentySecond.data.groups | ConvertTo-Json -Depth 20 -Compress
    if ($twentyLeft -ne $twentyRight) { throw 'Twenty-round offline replay differs' }
    $twentyNames = @($twentyFirst.data.groups | ForEach-Object { $_.items[0].id } | Select-Object -Unique)
    if ($twentyNames.Count -ne 20) { throw 'Same category must not repeat a material within one draw' }
    $randomPayload = @{ categories = @('plant'); count = 1; format = 'text'; online = $false } | ConvertTo-Json -Compress
    $random = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $randomPayload
    if ($null -eq $random.data.seed) { throw 'Random seed missing' }
    $history = Invoke-Api -Path '/api/muse/draws?limit=10'
    if ($history.data.Count -ne 5) { throw 'Expected 5 history rows (3 base draws + 2 twenty-round replays)' }
    if ($first.data.algorithm -ne 'java-random-v1') { throw 'Draw algorithm metadata missing' }
    if ($first.data.catalogFingerprint -ne $second.data.catalogFingerprint) { throw 'Catalog fingerprints differ for same pool' }

    $customPayload = @{ category = 'character'; name = 'Harbor watchmaker'; summary = 'A watchmaker who repairs damaged timelines but loses one memory after every repair.'; tags = @('custom', 'e2e') } | ConvertTo-Json -Compress
    $custom = Invoke-Api -Method 'POST' -Path '/api/muse/materials' -Body $customPayload
    $customId = $custom.data.id
    $updatePayload = @{ category = 'character'; name = 'Harbor clockmaker'; summary = 'A clockmaker who repairs broken clocks and hears a different future inside every mechanism.'; tags = @('custom', 'updated') } | ConvertTo-Json -Compress
    $updated = Invoke-Api -Method 'PUT' -Path "/api/muse/materials/$customId" -Body $updatePayload
    if ($updated.data.name -ne 'Harbor clockmaker') { throw 'Custom material update failed' }
    $found = Invoke-Api -Path '/api/muse/materials?category=character&q=Harbor&page=1&size=200'
    if (@($found.data.items | Where-Object { $_.id -eq $customId }).Count -ne 1) { throw 'Updated custom material not found' }

    $managementDraw = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body (@{ categories = @('event'); count = 1; format = 'markdown'; online = $false; seed = 99 } | ConvertTo-Json -Compress)
    $managementId = $managementDraw.data.id
    $favorite = Invoke-Api -Method 'PATCH' -Path "/api/muse/draws/$managementId" -Body (@{ favorite = $true; note = 'keep for review' } | ConvertTo-Json -Compress)
    if (-not $favorite.data.favorite) { throw 'Favorite update failed' }
    $favoriteRows = Invoke-Api -Path '/api/muse/draws?favoriteOnly=true&limit=20'
    if ($favoriteRows.data.Count -ne 1) { throw 'Favorite filter failed' }
    $original = Invoke-Api -Path "/api/muse/draws/$managementId"
    if ($original.data.content -ne $managementDraw.data.content) { throw 'Original history content changed' }
    $afterOriginalRead = Invoke-Api -Path '/api/muse/draws?limit=10'
    if ($afterOriginalRead.data.Count -ne 6) { throw 'Reading original history created a duplicate' }
    Invoke-Api -Method 'DELETE' -Path "/api/muse/draws/$managementId" | Out-Null
    Invoke-Api -Method 'DELETE' -Path "/api/muse/materials/$customId" | Out-Null
    $afterDelete = Invoke-Api -Path '/api/muse/materials?category=character&q=Harbor&page=1&size=200'
    if (@($afterDelete.data.items | Where-Object { $_.id -eq $customId }).Count -ne 0) { throw 'Custom material delete failed' }
    $scope = if ($OfflineOnly) { 'offline' } else { 'full' }
    $onlineFetched = $null
    $onlineStored = $null
    $onlineSummaryLength = $null
    $onlineStatus = 'not_run'
    if (-not $OfflineOnly) {
    $chineseQuery = [string]::Concat([char]0x690D, [char]0x7269)
    $refreshPayload = @{ categories = @('plant'); query = $chineseQuery; limit = 2 } | ConvertTo-Json -Compress
    $refresh = Invoke-Api -Method 'POST' -Path '/api/muse/materials/refresh' -Body $refreshPayload
    if ($refresh.data.warnings.Count -gt 0) { throw "Online refresh degraded: $($refresh.data.warnings -join ' | ')" }
    if ($refresh.data.categories[0].fetched -lt 1) { throw 'Online refresh returned no material' }
    $onlineFetched = $refresh.data.categories[0].fetched
    $onlineStored = $refresh.data.refreshedCount
    $encodedChineseQuery = [uri]::EscapeDataString($chineseQuery)
    $onlineMaterials = Invoke-Api -Path "/api/muse/materials?category=plant&q=$encodedChineseQuery&page=1&size=200"
    $onlineOnly = @($onlineMaterials.data.items | Where-Object { $_.source -eq 'wikipedia' })
    if ($onlineOnly.Count -lt 1) { throw 'No accessible online material after refresh' }
    $onlineSummaryLength = $onlineOnly[0].summary.Length
    if ($onlineSummaryLength -lt 20) { throw 'Online summary is too short to be a full introduction' }
    if ($onlineOnly[0].summary -match 'searchmatch') { throw 'Online summary contains search markup' }
    $onlineStatus = 'passed'
    }
    # 项目归属通道：项目 CRUD + 归档冻结 + 恢复。
    $project = Invoke-Api -Method POST -Path '/api/muse/projects' -Body '{"name":"e2e-project","description":"e2e"}'
    if ([string]::IsNullOrEmpty($project.data.id)) { throw 'Project create failed' }
    $projects = Invoke-Api -Path '/api/muse/projects'
    if ($projects.data.Count -lt 1) { throw 'Project list empty' }
    $projectArchived = Invoke-Api -Method POST -Path "/api/muse/projects/$($project.data.id)?action=archive" -Body '{}'
    if ($projectArchived.data.status -ne 'ARCHIVED') { throw 'Project archive failed' }
    $projectRestored = Invoke-Api -Method POST -Path "/api/muse/projects/$($project.data.id)?action=restore" -Body '{}'
    if ($projectRestored.data.status -ne 'ACTIVE') { throw 'Project restore failed' }

    # 抽卡目的通道：创建目的 -> 按目的抽卡 -> 结果仅来自该目的的词条组合；互斥与空组合必须被拒绝。
    $purposeItems = Invoke-Api -Path '/api/muse/materials?category=character&page=1&size=5'
    $purposeTermIds = @($purposeItems.data.items | Select-Object -First 3 | ForEach-Object { $_.id })
    if ($purposeTermIds.Count -ne 3) { throw 'Need 3 builtin character terms for purpose e2e' }
    $purposePayload = @{ projectId = $project.data.id; name = 'e2e-purpose'; description = 'e2e'; enabled = $true; materialIds = $purposeTermIds } | ConvertTo-Json -Compress
    $purpose = Invoke-Api -Method POST -Path '/api/muse/purposes' -Body $purposePayload
    if ([string]::IsNullOrEmpty($purpose.data.id)) { throw 'Purpose create failed' }
    $purposeDrawBody = @{ purposeId = $purpose.data.id; count = 2; format = 'json' } | ConvertTo-Json -Compress
    $purposeDraw = Invoke-Api -Method POST -Path '/api/muse/draws' -Body $purposeDrawBody
    if ($purposeDraw.data.groups.Count -ne 2) { throw 'Purpose draw group count mismatch' }
    foreach ($item in $purposeDraw.data.groups.items) {
        if ($purposeTermIds -notcontains $item.id) { throw "Purpose draw returned item outside composition: $($item.id)" }
    }
    if ($purposeDraw.data.purposeId -ne $purpose.data.id) { throw 'Purpose not recorded on draw result' }
    $mixedRejected = $false
    try {
        $mixed = @{ purposeId = $purpose.data.id; categories = @('character'); count = 1; format = 'json' } | ConvertTo-Json -Compress
        Invoke-Api -Method POST -Path '/api/muse/draws' -Body $mixed | Out-Null
    } catch { $mixedRejected = $true }
    if (-not $mixedRejected) { throw 'purposeId + categories must be rejected' }
    $emptyRejected = $false
    try {
        $empty = @{ projectId = $project.data.id; name = 'e2e-empty'; materialIds = @() } | ConvertTo-Json -Compress
        Invoke-Api -Method POST -Path '/api/muse/purposes' -Body $empty | Out-Null
    } catch { $emptyRejected = $true }
    if (-not $emptyRejected) { throw 'Purpose with zero terms must be rejected' }

    # 抽卡偏好通道（V9）：白名单偏好收窄目的池 -> 纯度断言 + 生效留痕 + 快照 + 同种子复现 + 未知偏好拒绝。
    $prefEntryIds = @($purposeTermIds | Select-Object -First 2)
    $prefPayload = @{ purposeId = $purpose.data.id; name = 'e2e-whitelist'; scope = 'category'; category = 'character'; mode = 'whitelist'; selector = @{ entryIds = $prefEntryIds }; params = @{ strict = $false }; enabled = $true; priority = 0 } | ConvertTo-Json -Depth 6 -Compress
    $pref = Invoke-Api -Method POST -Path '/api/muse/preferences' -Body $prefPayload
    if ([string]::IsNullOrEmpty($pref.data.id)) { throw 'Preference create failed' }
    $prefList = Invoke-Api -Path '/api/muse/preferences'
    if (@($prefList.data | Where-Object { $_.id -eq $pref.data.id }).Count -ne 1) { throw 'Preference list missing created row' }
    $prefDrawBody = @{ purposeId = $purpose.data.id; count = 2; format = 'json'; seed = 4242 } | ConvertTo-Json -Compress
    $prefDrawOne = Invoke-Api -Method POST -Path '/api/muse/draws' -Body $prefDrawBody
    $prefDrawTwo = Invoke-Api -Method POST -Path '/api/muse/draws' -Body $prefDrawBody
    $prefDrawIds = @($prefDrawOne.data.groups.items | Where-Object { $_.category -eq 'character' } | ForEach-Object { $_.id } | Select-Object -Unique)
    if ($prefDrawIds.Count -lt 1) { throw 'Preference draw returned no character item' }
    foreach ($drawnId in $prefDrawIds) {
        if ($prefEntryIds -notcontains $drawnId) { throw "Preference draw leaked item outside whitelist: $drawnId" }
    }
    $applied = @($prefDrawOne.data.appliedPreferences)
    if ($applied.Count -lt 1) { throw 'Applied preferences missing on draw result' }
    if ($applied[0].effect -ne 'applied') { throw "Applied preference effect unexpected: $($applied[0].effect)" }
    if ($null -eq $prefDrawOne.data.prefSnapshot) { throw 'Preference snapshot missing on draw result' }
    $prefLeft = $prefDrawOne.data.groups | ConvertTo-Json -Depth 20 -Compress
    $prefRight = $prefDrawTwo.data.groups | ConvertTo-Json -Depth 20 -Compress
    if ($prefLeft -ne $prefRight) { throw 'Preference draw replay differs for same seed' }
    $unknownPrefRejected = $false
    try {
        $unknownBody = @{ purposeId = $purpose.data.id; preferenceIds = @('does-not-exist'); count = 1; format = 'json' } | ConvertTo-Json -Compress
        Invoke-Api -Method POST -Path '/api/muse/draws' -Body $unknownBody | Out-Null
    } catch { $unknownPrefRejected = $true }
    if (-not $unknownPrefRejected) { throw 'Unknown preferenceId must be rejected' }

    # 标签与档案字段通道（V11）：categoryFields 下发 -> 标签 CRUD -> 素材带标签 -> 筛选交集 -> 合并归一 -> 停用拒绝。
    $fieldCount = @($bootstrap.data.categoryFields).Count
    if ($fieldCount -ne 98) { throw "Bootstrap categoryFields expected 98 rows, got $fieldCount" }
    $fictionSentinel = @($bootstrap.data.categoryFields | Where-Object { $_.categoryId -eq 'fiction-default' })
    if ($fictionSentinel.Count -ne 7) { throw 'Fiction-default sentinel rows missing' }
    $tagA = Invoke-Api -Method POST -Path '/api/muse/tags' -Body '{"name":"e2e-tag-a"}'
    if ([string]::IsNullOrEmpty($tagA.data.id)) { throw 'Tag create failed' }
    $tagDuplicateRejected = $false
    try { Invoke-Api -Method POST -Path '/api/muse/tags' -Body '{"name":"e2e-tag-a"}' | Out-Null } catch { $tagDuplicateRejected = $true }
    if (-not $tagDuplicateRejected) { throw 'Duplicate tag name must be rejected' }
    $tagB = Invoke-Api -Method POST -Path '/api/muse/tags' -Body '{"name":"e2e-tag-b"}'
    $taggedMaterial = Invoke-Api -Method POST -Path '/api/muse/materials' -Body '{"category":"character","name":"e2e-tagged-material","summary":"用于标签筛选通道验收的自定义素材描述文本，长度满足服务端校验要求。","tags":["e2e-tag-a"]}'
    if ([string]::IsNullOrEmpty($taggedMaterial.data.id)) { throw 'Tagged material create failed' }
    $filterBody = @{ categories = @('character'); tags = @('e2e-tag-a'); count = 1; format = 'json'; seed = 99 } | ConvertTo-Json -Compress
    $filterDraw = Invoke-Api -Method POST -Path '/api/muse/draws' -Body $filterBody
    if (-not ($filterDraw.data.groups.items | Where-Object { $_.id -eq $taggedMaterial.data.id })) { throw 'Tag filter must hit tagged material' }
    Invoke-Api -Method POST -Path "/api/muse/tags/$($tagA.data.id)?action=merge&targetId=$($tagB.data.id)" -Body '{}' | Out-Null
    $mergedTag = Invoke-Api -Path '/api/muse/tags'
    $mergedRow = @($mergedTag.data | Where-Object { $_.id -eq $tagA.data.id })[0]
    if ($mergedRow.status -ne 'MERGED' -or $mergedRow.mergedInto -ne $tagB.data.id) { throw 'Tag merge must leave MERGED pointer' }
    $filterNewBody = @{ categories = @('character'); tags = @('e2e-tag-b'); count = 1; format = 'json'; seed = 99 } | ConvertTo-Json -Compress
    $filterNewDraw = Invoke-Api -Method POST -Path '/api/muse/draws' -Body $filterNewBody
    if (-not ($filterNewDraw.data.groups.items | Where-Object { $_.id -eq $taggedMaterial.data.id })) { throw 'Filtering new name must normalize old-name material' }
    Invoke-Api -Method POST -Path "/api/muse/tags/$($tagB.data.id)?action=disable" -Body '{}' | Out-Null
    $disabledRejected = $false
    try { Invoke-Api -Method POST -Path '/api/muse/draws' -Body $filterNewBody | Out-Null } catch { $disabledRejected = $true }
    if (-not $disabledRejected) { throw 'Disabled tag filter must be rejected' }
    $restored = Invoke-Api -Method POST -Path "/api/muse/tags/$($tagB.data.id)?action=restore" -Body '{}'
    if ($restored.data.status -ne 'ACTIVE') { throw 'Tag restore failed' }
    $purposeTagExclusiveRejected = $false
    try {
        $exclusiveBody = @{ purposeId = $purpose.data.id; tags = @('e2e-tag-b'); count = 1; format = 'json' } | ConvertTo-Json -Compress
        Invoke-Api -Method POST -Path '/api/muse/draws' -Body $exclusiveBody | Out-Null
    } catch { $purposeTagExclusiveRejected = $true }
    if (-not $purposeTagExclusiveRejected) { throw 'Tag filter and purpose must be exclusive' }

    # 词条状态与分页通道（V12）：默认启用 -> 停用/启用切换 -> 抽卡装载池过滤 -> 筛选/白名单校验 -> 分页信封。
    $pageOne = Invoke-Api -Path '/api/muse/materials?category=character&page=1&size=5'
    $pageTwo = Invoke-Api -Path '/api/muse/materials?category=character&page=2&size=5'
    if ($pageOne.data.items.Count -ne 5 -or $pageTwo.data.items.Count -ne 5) { throw 'Pagination envelope item count mismatch' }
    if ($pageOne.data.page -ne 1 -or $pageOne.data.size -ne 5 -or $pageTwo.data.page -ne 2) { throw 'Pagination envelope fields mismatch' }
    if ($pageOne.data.total -lt 10) { throw 'Character pool too small for pagination check' }
    $overlap = @($pageOne.data.items | Where-Object { $pageTwo.data.items.id -contains $_.id })
    if ($overlap.Count -ne 0) { throw 'Pagination pages must not overlap' }
    $statusTag = Invoke-Api -Method POST -Path '/api/muse/tags' -Body '{"name":"e2e-status-tag"}'
    if ([string]::IsNullOrEmpty($statusTag.data.id)) { throw 'Status tag create failed' }
    $statusEntry = Invoke-Api -Method POST -Path '/api/muse/materials' -Body '{"category":"plant","name":"e2e-status-entry","summary":"用于状态切换与分页通道验收的自定义素材描述文本，长度满足服务端校验要求。","tags":["e2e-status-tag"]}'
    if ([string]::IsNullOrEmpty($statusEntry.data.id)) { throw 'Status entry create failed' }
    if ($statusEntry.data.status -ne 'ENABLED') { throw 'New material must default to ENABLED' }
    $stopped = Invoke-Api -Method POST -Path "/api/muse/materials/$($statusEntry.data.id)?action=disable" -Body '{}'
    if ($stopped.data.status -ne 'DISABLED') { throw 'Material disable failed' }
    $disabledView = Invoke-Api -Path '/api/muse/materials?category=plant&status=DISABLED&page=1&size=200'
    if (@($disabledView.data.items | Where-Object { $_.id -eq $statusEntry.data.id }).Count -ne 1) { throw 'Disabled material missing from DISABLED filter' }
    $enabledView = Invoke-Api -Path '/api/muse/materials?category=plant&status=ENABLED&page=1&size=200'
    if (@($enabledView.data.items | Where-Object { $_.id -eq $statusEntry.data.id }).Count -ne 0) { throw 'Disabled material must leave ENABLED pool' }
    # plant 为真实分类（无生成回退）：装载池仅剩停用词条时必须拒绝，而非回退生成。
    $disabledDrawBody = @{ categories = @('plant'); tags = @('e2e-status-tag'); count = 1; format = 'json'; seed = 11 } | ConvertTo-Json -Compress
    $disabledDrawRejected = $false
    try { Invoke-Api -Method POST -Path '/api/muse/draws' -Body $disabledDrawBody | Out-Null } catch { $disabledDrawRejected = $true }
    if (-not $disabledDrawRejected) { throw 'Disabled material must leave the draw pool' }
    $badStatusRejected = $false
    try { Invoke-Api -Path '/api/muse/materials?status=UNKNOWN' | Out-Null } catch { $badStatusRejected = $true }
    if (-not $badStatusRejected) { throw 'Unknown status filter must be rejected' }
    $badSortRejected = $false
    try { Invoke-Api -Path '/api/muse/materials?sort=unknown' | Out-Null } catch { $badSortRejected = $true }
    if (-not $badSortRejected) { throw 'Unknown sort must be rejected' }
    $restoredEntry = Invoke-Api -Method POST -Path "/api/muse/materials/$($statusEntry.data.id)?action=enable" -Body '{}'
    if ($restoredEntry.data.status -ne 'ENABLED') { throw 'Material enable failed' }
    $restoredDraw = Invoke-Api -Method POST -Path '/api/muse/draws' -Body $disabledDrawBody
    if (-not ($restoredDraw.data.groups.items | Where-Object { $_.id -eq $statusEntry.data.id })) { throw 'Re-enabled material must return to the draw pool' }
    Invoke-Api -Method DELETE -Path "/api/muse/materials/$($statusEntry.data.id)" | Out-Null

    # 组合通道（V13 P1）：维度字典下发 -> 组合 CRUD -> 槽位回显 -> 停用禁改 -> 启用 -> 删除。
    $comboDims = @($bootstrap.data.tagDimensions.PSObject.Properties.Name)
    if ($comboDims.Count -ne 12) { throw "Bootstrap tagDimensions expected 12 dimensions, got $($comboDims.Count)" }
    foreach ($requiredDim in @('命名', '主题')) {
        if ($comboDims -notcontains $requiredDim) { throw "Bootstrap tagDimensions missing '$requiredDim'" }
    }
    $comboEntryId = $purposeTermIds[0]
    $comboSlots = @(
        @{ name = 'e2e-slot-character'; categoryId = 'character'; count = 1 },
        @{ name = 'e2e-slot-entries'; entryIds = @($comboEntryId); count = 1 }
    )
    $comboPayload = @{ name = 'e2e-combo'; description = 'e2e'; slots = $comboSlots } | ConvertTo-Json -Depth 6 -Compress
    $combo = Invoke-Api -Method POST -Path '/api/muse/combos' -Body $comboPayload
    if ([string]::IsNullOrEmpty($combo.data.id)) { throw 'Combo create failed' }
    if ($combo.data.status -ne 'ENABLED') { throw 'Combo must default to ENABLED' }
    if (@($combo.data.slots).Count -ne 2) { throw 'Combo slot count mismatch' }
    if ($combo.data.slots[0].categoryId -ne 'character') { throw 'Combo category slot not echoed' }
    if (@($combo.data.slots[1].entryIds) -notcontains $comboEntryId) { throw 'Combo entryIds slot not echoed' }
    $comboList = Invoke-Api -Path '/api/muse/combos'
    if (@($comboList.data | Where-Object { $_.id -eq $combo.data.id }).Count -ne 1) { throw 'Combo list missing created row' }
    $comboDetail = Invoke-Api -Path "/api/muse/combos/$($combo.data.id)"
    if (@($comboDetail.data.slots).Count -ne 2) { throw 'Combo detail slot roundtrip failed' }
    $comboEmptySlotsRejected = $false
    try {
        Invoke-Api -Method POST -Path '/api/muse/combos' -Body '{"name":"e2e-combo-empty","slots":[]}' | Out-Null
    } catch { $comboEmptySlotsRejected = $true }
    if (-not $comboEmptySlotsRejected) { throw 'Combo without slots must be rejected' }
    $comboOversizeRejected = $false
    try {
        $comboOversizeSlots = @(@{ name = 'e2e-slot-over'; categoryId = 'character'; count = 99 })
        Invoke-Api -Method POST -Path '/api/muse/combos' -Body (@{ name = 'e2e-combo-over'; slots = $comboOversizeSlots } | ConvertTo-Json -Depth 6 -Compress) | Out-Null
    } catch { $comboOversizeRejected = $true }
    if (-not $comboOversizeRejected) { throw 'Combo slot count over maximum must be rejected' }
    $comboUpdateSlots = @(@{ name = 'e2e-slot-single'; categoryId = 'world'; count = 2 })
    $comboUpdated = Invoke-Api -Method PUT -Path "/api/muse/combos/$($combo.data.id)" -Body (@{ name = 'e2e-combo-renamed'; slots = $comboUpdateSlots } | ConvertTo-Json -Depth 6 -Compress)
    if ($comboUpdated.data.name -ne 'e2e-combo-renamed') { throw 'Combo update failed' }
    if (@($comboUpdated.data.slots).Count -ne 1 -or $comboUpdated.data.slots[0].categoryId -ne 'world') { throw 'Combo slot replacement failed' }
    $comboDisabled = Invoke-Api -Method POST -Path "/api/muse/combos/$($combo.data.id)?action=disable" -Body '{}'
    if ($comboDisabled.data.status -ne 'DISABLED') { throw 'Combo disable failed' }
    $comboUpdateWhileDisabledRejected = $false
    try {
        Invoke-Api -Method PUT -Path "/api/muse/combos/$($combo.data.id)" -Body (@{ name = 'e2e-combo-while-disabled'; slots = $comboUpdateSlots } | ConvertTo-Json -Depth 6 -Compress) | Out-Null
    } catch { $comboUpdateWhileDisabledRejected = $true }
    if (-not $comboUpdateWhileDisabledRejected) { throw 'Disabled combo must reject updates' }
    $comboEnabled = Invoke-Api -Method POST -Path "/api/muse/combos/$($combo.data.id)?action=enable" -Body '{}'
    if ($comboEnabled.data.status -ne 'ENABLED') { throw 'Combo enable failed' }

    # 组合抽卡通道（V13/P2）：comboId 入口 -> 单组按槽位展开带 slotName -> slot_seed 复现 -> 互斥族 -> 停用拒抽 -> 历史回显。
    $comboDrawBody = @{ comboId = $combo.data.id; count = 1; format = 'json'; online = $false; seed = 888 } | ConvertTo-Json -Compress
    $comboDraw = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $comboDrawBody
    if ($comboDraw.data.algorithm -ne 'java-random-c1') { throw 'Combo draw algorithm must be java-random-c1' }
    if ($comboDraw.data.comboId -ne $combo.data.id) { throw 'Combo draw must echo comboId' }
    if ($null -eq $comboDraw.data.comboSnapshot -or $comboDraw.data.comboSnapshot.name -ne 'e2e-combo-renamed') { throw 'Combo snapshot missing or stale' }
    if (@($comboDraw.data.comboSnapshot.slots).Count -ne 1) { throw 'Combo snapshot must carry current slot definition' }
    if ($comboDraw.data.groups.Count -ne 1) { throw 'One combo draw must yield exactly one group' }
    $comboItems = @($comboDraw.data.groups[0].items)
    if ($comboItems.Count -ne 2) { throw "Combo items must expand by slot count (world x2), got $($comboItems.Count)" }
    foreach ($item in $comboItems) {
        if ($item.slotName -ne 'e2e-slot-single') { throw "Combo item must carry slotName, got $($item.slotName)" }
        if ($item.category -ne 'world') { throw "Combo slot must draw from its category pool, got $($item.category)" }
    }
    if ($comboItems[0].id -eq $comboItems[1].id) { throw 'Slot must draw without replacement' }
    $comboReplay = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $comboDrawBody
    $comboLeft = $comboDraw.data.groups | ConvertTo-Json -Depth 20 -Compress
    $comboRight = $comboReplay.data.groups | ConvertTo-Json -Depth 20 -Compress
    if ($comboLeft -ne $comboRight) { throw 'Combo draw replay differs for same seed' }
    if ($comboDraw.data.catalogFingerprint -ne $comboReplay.data.catalogFingerprint) { throw 'Combo fingerprint must be stable for same seed' }
    if ($comboDraw.data.catalogFingerprint.Length -ne 64) { throw 'Combo fingerprint must be 64-hex' }
    $comboOtherSeed = Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body (@{ comboId = $combo.data.id; count = 1; format = 'json'; online = $false; seed = 889 } | ConvertTo-Json -Compress)
    if ($comboOtherSeed.data.seed -ne 889) { throw 'Combo draw must honor explicit seed' }
    $comboCategoriesRejected = $false
    try {
        Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body (@{ comboId = $combo.data.id; categories = @('world'); count = 1; format = 'json'; seed = 1 } | ConvertTo-Json -Compress) | Out-Null
    } catch { $comboCategoriesRejected = $true }
    if (-not $comboCategoriesRejected) { throw 'ComboId with categories must be rejected' }
    $comboPurposeRejected = $false
    try {
        Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body (@{ comboId = $combo.data.id; purposeId = $purpose.data.id; count = 1; format = 'json'; seed = 1 } | ConvertTo-Json -Compress) | Out-Null
    } catch { $comboPurposeRejected = $true }
    if (-not $comboPurposeRejected) { throw 'ComboId with purposeId must be rejected' }
    $comboCountRejected = $false
    try {
        Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body (@{ comboId = $combo.data.id; count = 2; format = 'json'; seed = 1 } | ConvertTo-Json -Compress) | Out-Null
    } catch { $comboCountRejected = $true }
    if (-not $comboCountRejected) { throw 'Combo channel requires count=1' }
    Invoke-Api -Method 'POST' -Path "/api/muse/combos/$($combo.data.id)?action=disable" -Body '{}' | Out-Null
    $comboDisabledDrawRejected = $false
    try {
        Invoke-Api -Method 'POST' -Path '/api/muse/draws' -Body $comboDrawBody | Out-Null
    } catch { $comboDisabledDrawRejected = $true }
    if (-not $comboDisabledDrawRejected) { throw 'Disabled combo must reject draws' }
    Invoke-Api -Method 'POST' -Path "/api/muse/combos/$($combo.data.id)?action=enable" -Body '{}' | Out-Null
    $comboHistory = Invoke-Api -Path '/api/muse/draws?limit=20'
    $comboHistoryMatch = @($comboHistory.data | Where-Object { $_.id -eq $comboDraw.data.id })
    if ($comboHistoryMatch.Count -ne 1) { throw 'Combo draw history row missing' }
    if ($comboHistoryMatch[0].comboId -ne $combo.data.id -or $null -eq $comboHistoryMatch[0].comboSnapshot) { throw 'Combo history echo missing comboId/comboSnapshot' }
    $comboDeleted = Invoke-Api -Method DELETE -Path "/api/muse/combos/$($combo.data.id)"
    if (-not $comboDeleted.data.deleted) { throw 'Combo delete failed' }

    # 词条批量导入导出通道（V14）：导入计数/容错/同名跳过 -> 空列表与 GET 方法拒绝 -> 导出结构（含停用）-> 回灌幂等 -> 按 id 清理。
    $importPayload = @{
        items = @(
            @{ category = 'plant'; name = 'e2e-import-entry-a'; summary = '批量导入通道验收的第一条词条，验证导入计数与标签落库。'; tags = @('e2e-import') },
            @{ category = 'plant'; name = 'e2e-import-entry-b'; summary = '批量导入通道验收的第二条词条，导入即为停用状态。'; tags = @(); status = 'DISABLED' },
            @{ category = 'plant'; name = 'e2e-import-entry-a'; summary = '与第一条同名，应被跳过而不是再次写入数据库。'; tags = @() },
            @{ category = 'no-such-category'; name = 'e2e-import-invalid'; summary = '分类不存在应单条失败且不阻断后续条目处理。'; tags = @() }
        )
    } | ConvertTo-Json -Depth 6 -Compress
    $importResult = Invoke-Api -Method 'POST' -Path '/api/muse/materials/import' -Body $importPayload
    if ($importResult.data.total -ne 4 -or $importResult.data.imported -ne 2 -or $importResult.data.skipped -ne 1 -or $importResult.data.failed -ne 1) { throw "Import counters mismatch: $($importResult.data | ConvertTo-Json -Compress)" }
    if ($importResult.data.errors[0].index -ne 3) { throw 'Import error must carry original index' }
    $importEmptyRejected = $false
    try { Invoke-Api -Method 'POST' -Path '/api/muse/materials/import' -Body '{"items":[]}' | Out-Null } catch { $importEmptyRejected = $true }
    if (-not $importEmptyRejected) { throw 'Empty import list must be rejected' }
    $importMethodRejected = $false
    try { Invoke-Api -Path '/api/muse/materials/import' | Out-Null } catch { $importMethodRejected = $true }
    if (-not $importMethodRejected) { throw 'Import endpoint must reject GET (405)' }
    $export = Invoke-Api -Path '/api/muse/materials/export?category=plant'
    if ($export.data.kind -ne 'hermitix-muse-materials' -or $export.data.version -ne 1) { throw 'Export envelope missing kind/version' }
    $exportedRows = @($export.data.items | Where-Object { $_.name -like 'e2e-import-*' })
    if ($exportedRows.Count -ne 2) { throw "Export must contain both imported entries, got $($exportedRows.Count)" }
    $exportedDisabled = @($exportedRows | Where-Object { $_.status -eq 'DISABLED' })
    if ($exportedDisabled.Count -ne 1) { throw 'Export must include the disabled imported entry' }
    if ([string]::IsNullOrEmpty($exportedRows[0].id)) { throw 'Export item must carry id for audit' }
    # 回灌幂等：整包（含 id 等导出侧字段）重导 → 全部同名跳过，库中不产生重复。
    $roundTripBody = @{ items = @($export.data.items | ForEach-Object { $_ }) } | ConvertTo-Json -Depth 6 -Compress
    $roundTrip = Invoke-Api -Method 'POST' -Path '/api/muse/materials/import' -Body $roundTripBody
    if ($roundTrip.data.imported -ne 0 -or $roundTrip.data.skipped -ne $roundTrip.data.total) { throw 'Round-trip reimport must be fully idempotent' }
    # 清理：按导出 item 的 id 删除（含停用词条），验证导出 id 可直接用于管理操作。
    foreach ($row in $exportedRows) {
        Invoke-Api -Method 'DELETE' -Path "/api/muse/materials/$($row.id)" | Out-Null
    }
    $afterCleanup = Invoke-Api -Path '/api/muse/materials/export?category=plant'
    if (@($afterCleanup.data.items | Where-Object { $_.name -like 'e2e-import-*' }).Count -ne 0) { throw 'Imported entries cleanup failed' }

    $report = [ordered]@{
        status = 'passed'
        scope = $scope
        onlineStatus = $onlineStatus
        health = 'UP'
        categories = $categories.data.Count
        bootstrapCategories = $bootstrap.data.categories.Count
        bootstrapSettings = ($bootstrap.data.settings.PSObject.Properties.Name.Count)
        categoryFields = $fieldCount
        seededGroups = $first.data.groups.Count
        replayIdentical = ($left -eq $right)
        fictionCategories = $fictionCategories.Count
        realCategories = $realCategories.Count
        characterTermDimensions = 'single-dimension'
        twentyRoundGroups = $twentyFirst.data.groups.Count
        twentyRoundReplayIdentical = ($twentyLeft -eq $twentyRight)
        twentyRoundUniqueMaterials = $twentyNames.Count
        randomSeed = $random.data.seed
        historyCount = $history.data.Count
        onlineFetched = $onlineFetched
        onlineStored = $onlineStored
        onlineSummaryLength = $onlineSummaryLength
        algorithm = $first.data.algorithm
        fingerprintMatched = ($first.data.catalogFingerprint -eq $second.data.catalogFingerprint)
        customCrud = $true
        purposeChannel = 'passed'
        preferenceChannel = 'passed'
        projectChannel = 'passed'
        tagChannel = 'passed'
        entryChannel = 'passed'
        comboChannel = 'passed'
        comboDrawChannel = 'passed'
        comboDrawAlgorithm = $comboDraw.data.algorithm
        comboDrawItems = $comboItems.Count
        comboDrawReplayIdentical = ($comboLeft -eq $comboRight)
        comboDrawExclusive = $comboCategoriesRejected -and $comboPurposeRejected -and $comboCountRejected
        importExportChannel = 'passed'
        importCounters = "$($importResult.data.imported)+$($importResult.data.skipped)+$($importResult.data.failed)"
        exportRoundTripIdempotent = ($roundTrip.data.imported -eq 0 -and $roundTrip.data.skipped -eq $roundTrip.data.total)
        bootstrapTagDimensions = ($bootstrap.data.tagDimensions.PSObject.Properties.Name.Count)
        favoriteFilter = $true
        originalReadWithoutDuplicate = $true
        startedAt = $startedAt.ToString('o')
        endedAt = (Get-Date).ToUniversalTime().ToString('o')
    }
    $json = $report | ConvertTo-Json -Depth 6
    $json | Out-File -LiteralPath (Join-Path $reportRoot 'e2e-result.json') -Encoding utf8
    Write-Output $json
} catch {
    $failure = [ordered]@{ status = 'failed'; error = $_.Exception.Message; startedAt = $startedAt.ToString('o'); endedAt = (Get-Date).ToUniversalTime().ToString('o') } | ConvertTo-Json -Depth 5
    $failure | Out-File -LiteralPath (Join-Path $reportRoot 'e2e-result.json') -Encoding utf8
    Write-Output $failure
    throw
} finally {
    if ($null -ne $process -and -not $process.HasExited) {
        Stop-Process -Id $process.Id -Force
        $process.WaitForExit()
    }
}
