param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# generate-settings-key-inventory.ps1 - rebuild the settings key inventory from the migrations (2026-12-11)
#
# Purpose: muse_setting held 38 live keys and NOTHING listed them: the contract mentioned one of them in a
#   single 413 description, the architecture document mentioned none, and the release runbook listed only the
#   checks. An operator could not find out which knobs exist, what their defaults are, or whether a change
#   takes effect immediately. A key nobody can find is a key nobody can use -- and a new key (the oversized
#   request close grace) would have shipped invisible.
#
#   This generator derives the inventory from the migrations themselves, so the table cannot drift from the
#   database: every INSERT INTO muse_setting is parsed (key, default, type, min, max, description, source
#   migration) and keys removed by a DELETE are listed separately with the migration that removed them.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/generate-settings-key-inventory.ps1
# Output: docs/方案文档/设置键总表.md (regenerated); stdout reports the counts.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$migrationsDir = Join-Path $root 'server\src\main\resources\db\migration'
$target = Join-Path $root 'docs\方案文档\设置键总表.md'

$insertPattern = "\('(?<key>[a-z][a-z0-9_.]*)',\s*'(?<value>[^']*)',\s*'(?<type>[a-z]+)'(?:,\s*(?<min>-?\d+))?(?:,\s*(?<max>-?\d+))?,\s*'(?<desc>[^']*)'\)"
$deletePattern = "DELETE\s+FROM\s+muse_setting\s+WHERE\s+setting_key\s+LIKE\s+'(?<pattern>[^']*)'"

# Apply the migrations in order: a key inserted by V13 and removed by V15 is NOT live any more. Listing it as
# live would be wrong (the live count is 38, not 43), so the generator keeps a live set and applies the DELETEs.
$liveByKey = @{}
$removed = @()
foreach ($file in (Get-ChildItem $migrationsDir -File -Filter '*.sql' | Sort-Object Name)) {
    $text = [System.IO.File]::ReadAllText($file.FullName)
    foreach ($match in [regex]::Matches($text, $insertPattern)) {
        $liveByKey[$match.Groups['key'].Value] = [pscustomobject]@{
            key = $match.Groups['key'].Value
            value = $match.Groups['value'].Value
            type = $match.Groups['type'].Value
            min = $match.Groups['min'].Value
            max = $match.Groups['max'].Value
            desc = $match.Groups['desc'].Value
            migration = $file.Name
        }
    }
    foreach ($match in [regex]::Matches($text, $deletePattern)) {
        $pattern = $match.Groups['pattern'].Value
        $removed += [pscustomobject]@{ pattern = $pattern; migration = $file.Name }
        # Translate the SQL LIKE pattern into a PowerShell -like wildcard: % is the SQL wildcard; . is already literal in -like.
        $wildcard = $pattern.Replace('%', '*')
        foreach ($key in @($liveByKey.Keys)) {
            if ($key -like $wildcard) { $liveByKey.Remove($key) }
        }
    }
}
# Where is each key read? The startup class reads its settings once (a change needs a restart), the other
# service classes read them per request (a change takes effect on the next request). A key the server does
# not read itself is only shipped to the clients through bootstrap, and saying so is more honest than guessing.
$serverSources = @()
foreach ($source in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $serverSources += [pscustomobject]@{
        name = $source.Name
        text = [System.IO.File]::ReadAllText($source.FullName)
    }
}
$startupSources = @($serverSources | Where-Object { $_.name -eq 'MuseServerApplication.java' })
$otherSources = @($serverSources | Where-Object { $_.name -ne 'MuseServerApplication.java' })

# Which server classes read each key? An operator changing a value needs to know what it touches, so the table
# names the consumer instead of leaving it implicit. A key that no server class reads is only shipped to the clients
# through bootstrap, and that is stated as such.
$serverSources = @()
foreach ($source in (Get-ChildItem (Join-Path $root 'server\src\main\java') -Recurse -File -Filter '*.java')) {
    $serverSources += [pscustomobject]@{
        name = $source.Name -replace '\.java$', ''
        text = [System.IO.File]::ReadAllText($source.FullName)
    }
}
function Get-SettingConsumers {
    param([string]$Key)
    $readers = @()
    foreach ($source in $serverSources) {
        if ($source.text -match ('setting(Int)?\("' + [regex]::Escape($Key) + '"')) { $readers += $source.name }
    }
    if ($readers.Count -eq 0) { return '仅客户端（bootstrap 全量下发，服务端不直接读取）' }
    return (($readers | Sort-Object -Unique) -join '、')
}

function Get-SettingEffectTiming {
    param([string]$Key)
    foreach ($source in $startupSources) {
        if ($source.text.Contains($Key)) { return '启动期（改后需重启进程）' }
    }
    foreach ($source in $otherSources) {
        if ($source.text.Contains($Key)) { return '请求期（改后下次请求即生效）' }
    }
    return '仅随 bootstrap 下发客户端（服务端不直接读取）'
}

$live = @($liveByKey.Values | Sort-Object key)
$removed = @($removed | Sort-Object pattern)

$lines = [System.Collections.Generic.List[string]]::new()
$lines.Add('# 设置键总表（muse_setting）')
$lines.Add('')
$lines.Add('> **本文件由 `scripts/generate-settings-key-inventory.ps1` 从 `server/src/main/resources/db/migration/*.sql` 自动生成**')
$lines.Add('> ⇒ **不要手工编辑**；改表请改迁移后重跑生成器（门禁第 76 步校验本表与迁移一致）。')
$lines.Add('>')
$lines.Add('> 设置键是**运行时可调的单一事实源**：服务端在启动或请求时读库，改库即时生效（个别注明需重启）。')
$lines.Add('> 每个键的**权威校验**在服务端（`catalog.settingInt`）：缺键或越界会抛配置错误并阻止启动，这是有意的 —— 配置缺失应当立刻暴露，而不是悄悄用默认值。')
$lines.Add('')
$lines.Add(('**在用键 ' + $live.Count + ' 个**' + $(if ($removed.Count -gt 0) { '；**已下线 ' + (($removed | ForEach-Object { $_.pattern }) -join '、') + '**' } else { '' })))
$lines.Add('')
$lines.Add('| 设置键 | 默认值 | 类型 | 最小 | 最大 | 作用 | 生效时机 | 消费方（读取该键的服务端类） | 来源迁移 |')
$lines.Add('|---|---|---|---|---|---|---|---|---|')
foreach ($item in $live) {
    $min = if ($item.min) { $item.min } else { '—' }
    $max = if ($item.max) { $item.max } else { '—' }
    $lines.Add('| `' + $item.key + '` | ' + $item.value + ' | ' + $item.type + ' | ' + $min + ' | ' + $max + ' | ' + $item.desc + ' | ' + (Get-SettingEffectTiming $item.key) + ' | ' + (Get-SettingConsumers $item.key) + ' | ' + $item.migration + ' |')
}
$lines.Add('')
if ($removed.Count -gt 0) {
    $lines.Add('## 已下线的键')
    $lines.Add('')
    $lines.Add('| 键模式 | 下线迁移 | 原因 |')
    $lines.Add('|---|---|---|')
    foreach ($item in $removed) {
        $lines.Add('| `' + $item.pattern + '` | ' + $item.migration + ' | 该功能整体下线，相关设置键一并移除（不再可调，也不再出现在上面清单） |')
    }
    $lines.Add('')
}
$lines.Add('## 使用与校验')
$lines.Add('')
$lines.Add('- **改键**：更新 `muse_setting` 表对应行（建议留痕：改前记下旧值）；服务端多数键**下次请求即生效**，少数启动期读取的键（见「作用」列注明）需重启进程。')
$lines.Add('- **越界即失败**：值超出「最小/最大」列区间时，服务端拒绝启动并报「业务配置不在允许范围」，不会静默截断。')
$lines.Add('- **一致性**：门禁第 76 步（`check-settings-key-inventory.ps1`）校验本表与迁移登记的键**双向一致** ⇒ 新增或删除设置键却忘记重跑生成器 ⇒ 门禁当场拦下。')
$lines.Add('')

if ($DryRun) {
    Write-Output ('dry run: ' + $live.Count + ' live key(s), ' + $removed.Count + ' removal pattern(s), target=' + $target)
    exit 0
}
$text = ($lines -join [char]10) + [char]10
[System.IO.File]::WriteAllText($target, $text, (New-Object System.Text.UTF8Encoding($false)))
Write-Output ('settings key inventory regenerated: ' + $target)
Write-Output ('  live=' + $live.Count + ' removed_patterns=' + $removed.Count + ' bytes=' + (Get-Item $target).Length)
