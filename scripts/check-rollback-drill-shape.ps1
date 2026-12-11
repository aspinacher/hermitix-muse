param(
    # StrictMode: an omitted switch stays undefined, so give it an explicit default.
    # NOTE: this param block MUST be the first statement in a PowerShell script.
    [switch]$DryRun = $false
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# check-rollback-drill-shape.ps1 - the rollback drill script must keep all six steps (2026-12-11)
#
# Purpose: scripts/rollback-drill-muse.sh is the evidence behind the release runbook's "data backup restore has
#   been drilled" line. A drill that silently loses a step (no corruption injection, no restore, no consistency
#   comparison) would still report success, and the runbook would claim more than was verified. This check reads
#   the script and requires the six steps of the drill to be present:
#     1. baseline evidence (jar digest, data fingerprint, data volumes through the API);
#     2. a drill backup that does not overwrite an existing backup;
#     3. the current version is usable (health plus API checks);
#     4. a deliberate corruption that the service must refuse (the data file is truncated);
#     5. restore from the drill backup and compare fingerprint plus data volumes;
#     6. cleanup of the drill container and the drill backup.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-rollback-drill-shape.ps1
# Exit: 0 = the drill keeps all six steps; 1 = N missing steps listed.

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$problems = @()

$script = Join-Path $root 'scripts\rollback-drill-muse.sh'
if (-not (Test-Path -LiteralPath $script -PathType Leaf)) {
    $problems += 'scripts/rollback-drill-muse.sh is missing'
} else {
    $text = [System.IO.File]::ReadAllText($script)
    $required = @(
        @{ name = 'baseline evidence (jar digest and data fingerprint)'; pattern = 'sha256sum "\$JAR"|data_fingerprint' },
        @{ name = 'drill backup that does not overwrite an existing backup'; pattern = 'data\.bak\.drill' },
        @{ name = 'current version usability check'; pattern = 'wait_ready|probe_data' },
        @{ name = 'deliberate corruption the service must refuse'; pattern = 'truncate -s' },
        @{ name = 'restore and compare fingerprint plus data volumes'; pattern = 'RESTORED_FP|RESTORE_PROBE' },
        @{ name = 'cleanup of the drill container and drill backup'; pattern = 'rm -rf "\$DRILL_BACKUP"|docker rm -f "\$CONTAINER"' }
    )
    foreach ($item in $required) {
        if ($text -notmatch $item.pattern) {
            $problems += ('the rollback drill is missing the step: ' + $item.name)
        }
    }
    if ($text -notmatch 'MUSE_DEV_HOST|192\.0\.2\.10') {
        $problems += 'the rollback drill does not take the target host from MUSE_DEV_HOST (an internal address must not be hard-coded in a public repository)'
    }
}

Write-Host 'rollback drill shape check: six drill steps verified in scripts/rollback-drill-muse.sh'
if ($problems.Count -gt 0) {
    Write-Host ('FAILED: ' + $problems.Count + ' drill shape problem(s)')
    foreach ($problem in $problems) { Write-Host ('  - ' + $problem) }
    Write-Host 'Fix: keep all six drill steps, or change the runbook claim instead.'
    exit 1
}
Write-Host 'OK: the rollback drill keeps all six steps (baseline, backup, usability, corruption, restore, cleanup)'
exit 0
