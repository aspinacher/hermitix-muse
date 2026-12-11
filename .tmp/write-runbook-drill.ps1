$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$vol = Get-ChildItem (Join-Path $root 'docs\交付成果\发布运行手册-分卷') -File -Filter '*卷02.md' | Select-Object -First 1
$path = $vol.FullName
$text = [System.IO.File]::ReadAllText($path)
$old = '- **0.3.0 是最近一个已发布的完整版本**，可作为回退目标；但**回滚演练尚未执行**，不能声称已验证。'
$new = @'
- **0.3.0 是最近一个已发布的完整版本**，可作为回退目标；**该 jar 不在 dev01 上，因此「回退到上一版本 jar」仍未在真实环境演练过**。
- **数据备份恢复已演练通过（2026-12-11，dev01）**：`cmd /c "ssh root@%MUSE_DEV_HOST% bash -s < scripts\rollback-drill-muse.sh"`（目标主机由 `MUSE_DEV_HOST` 环境变量提供）⇒
  ① 基线：jar `09da8d72…`、数据指纹 `13d7d0af…`、数据量 `categories=12 / materials=2438 / bootstrapBytes=14520`；
  ② **故障注入**：H2 数据文件截断一半 ⇒ 服务 90 秒未就绪 ⇒ **损坏被检出**（早期用「尾部追加垃圾字节」时 H2 能容忍、服务照常起，**检不出问题 ⇒ 已改为截断**）；
  ③ **回退恢复**：从演练备份还原 ⇒ **数据指纹与数据量与基线完全一致**、服务正常就绪 ⇒ **通过**；
  ④ 清理：演练容器与演练备份已删，**既有备份 `/data/muse/data.bak.20261210-035032` 未动**。
- **演练范围限定（如实）**：本演练验证的是**数据备份与恢复**（含损坏检出）；**不包含**「回退到上一版本 jar」与「流量切换」，后者仍需在发布 0.4.0 时实测。
'@
if ($text.Contains($old)) {
    $text = $text.Replace($old, $new.TrimEnd())
    [System.IO.File]::WriteAllText($path, $text, (New-Object System.Text.UTF8Encoding($false)))
    Write-Output 'rollback section rewritten'
} elseif ($text.Contains('数据备份恢复已演练通过')) {
    Write-Output 'rollback section already rewritten'
} else {
    Write-Output 'ANCHOR MISSING'
    exit 1
}
# read back and prove the new text is on disk
$verify = [System.IO.File]::ReadAllText($path)
Write-Output ('verified_has_drill_evidence=' + $verify.Contains('数据备份恢复已演练通过'))
Write-Output ('verified_has_scope_note=' + $verify.Contains('演练范围限定'))
Write-Output ('verified_old_line_gone=' + (-not $verify.Contains('回滚演练尚未执行')))
Write-Output ('bytes=' + (Get-Item $path).Length)
