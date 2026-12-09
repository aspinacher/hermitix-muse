# check-dry-run-coverage.ps1 - every destructive CLI command must offer a --dry-run path (2026-12-09)
#
# Purpose: `--dry-run` is only useful if it covers **all** destructive commands. The first
#   implementation covered delete / disable / archive but missed `materials update` -- the
#   actually most irreversible operation (PUT full overwrite: old values are dropped with no
#   undo). This check makes the coverage requirement explicit and executable.
#
# Usage: pwsh -File scripts/check-dry-run-coverage.ps1
# Exit: 0 = every destructive command has a dry-run branch; 1 = N uncovered commands listed.
#
# How it works: for each destructive command arm, the command's match arm must contain a
#   `cli.dry_run` guard. A missing guard means the command executes destructively even when
#   the user asked for a preview.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))

$rules = @(
    [pscustomobject]@{
        Command = 'materials delete'
        File = 'crates/muse-cli/src/run_admin.rs'
        Arm = 'MaterialsCommand::Delete'
        Why = '删除词条不可恢复。'
    },
    [pscustomobject]@{
        Command = 'materials disable'
        File = 'crates/muse-cli/src/run_admin.rs'
        Arm = 'MaterialsCommand::Disable'
        Why = '停用会改变抽卡池。'
    },
    [pscustomobject]@{
        Command = 'materials update'
        File = 'crates/muse-cli/src/run_admin.rs'
        Arm = 'MaterialsCommand::Update'
        Why = 'PUT 全量覆盖：旧值不保留、无 undo，是最不可逆的操作。'
    },
    [pscustomobject]@{
        Command = 'projects archive'
        File = 'crates/muse-cli/src/run_projects.rs'
        Arm = 'ProjectsCommand::Archive'
        Why = '归档会冻结名下全部抽卡目的。'
    }
)

$problems = @()
foreach ($rule in $rules) {
    $path = Join-Path $root ($rule.File -replace '/', '\')
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $problems += "$($rule.Command): 目标文件不存在 $($rule.File)"
        continue
    }
    $lines = [System.IO.File]::ReadAllLines($path)
    $armIndex = -1
    for ($i = 0; $i -lt $lines.Length; $i++) {
        if ($lines[$i].Contains($rule.Arm)) { $armIndex = $i; break }
    }
    if ($armIndex -lt 0) {
        $problems += "$($rule.Command): 找不到命令分支 $($rule.Arm)（$($rule.File)）"
        continue
    }
    # Look ahead up to 30 lines for the dry-run guard inside this match arm.
    $hasGuard = $false
    $end = [Math]::Min($armIndex + 30, $lines.Length)
    for ($i = $armIndex; $i -lt $end; $i++) {
        if ($lines[$i].Contains('cli.dry_run')) { $hasGuard = $true; break }
        # Stop at the next command arm (a new match arm means we left this one).
        if ($i -gt $armIndex -and $lines[$i] -match '^\s+(MaterialsCommand|ProjectsCommand|FavoritesCommand)::') { break }
    }
    if (-not $hasGuard) {
        $problems += "$($rule.Command) 缺少 --dry-run 分支（$($rule.File) 的 $($rule.Arm)）——$($rule.Why)"
    }
}

Write-Host ('dry-run coverage check: ' + $rules.Count + ' destructive command(s) checked')
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' command(s) without dry-run coverage')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    exit 1
}
Write-Host 'OK: every destructive command offers a --dry-run path'
exit 0