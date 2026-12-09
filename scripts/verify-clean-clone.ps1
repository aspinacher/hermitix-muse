# verify-clean-clone.ps1 - prove a FRESH clone of this repo builds and passes every gate (2026-12-10)
#
# Purpose: the release script has a "G7 clean-clone verify" step, but the dry-run skips it, so it had
#   never actually run in this project. It checks the thing that matters for a release: can somebody
#   else clone the repository and get a working build? That catches assumptions the working tree
#   hides -- untracked files the build depends on, path assumptions, ignored files that should be
#   committed, or scripts that only work because of local state.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts/verify-clean-clone.ps1
#   -Source <path>   clone source (default: this repository, local clone; use the remote URL to
#                    exercise the real remote)
#   -SkipGates       clone + install dev tools only (skip the three gates)
# Exit: 0 = the fresh clone installed its tools and passed every gate; 1 = N steps failed.
#
# The clone lands under <workspace>/.tmp/ (inside the workspace, per the file-output scope rule) and
# is removed afterwards. Nothing outside the workspace is touched.

param(
    [string]$Source = '',
    [switch]$SkipGates
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$tmpRoot = Join-Path $root '.tmp'
$cloneDir = Join-Path $tmpRoot ('clean-clone-' + [System.Guid]::NewGuid().ToString('N').Substring(0, 8))
$javaHome = 'D:\SoftWare\jdk\jdk-25.0.5.1+2'
$maven = 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd'

if ([string]::IsNullOrWhiteSpace($Source)) { $Source = $root }

function Write-Step {
    param([string]$Name, [string]$Status, [string]$Detail = '')
    Write-Output ("[{0}] {1} {2}" -f $Name, $Status, $Detail)
}

New-Item -ItemType Directory -Force -Path $tmpRoot | Out-Null
try {
    # Command level only (never touch global config): this machine's .git is owned by a different
    # SID than the current user, and git also walks the source .git subtree during clone, so the
    # per-path safe.directory used elsewhere in this repo is not enough here.
    & git -c 'safe.directory=*' clone --quiet $Source $cloneDir
    if ($LASTEXITCODE -ne 0) { throw "git clone failed (exit=$LASTEXITCODE) from $Source" }
    Write-Step 'clone' 'passed' $Source

    $installer = Join-Path $cloneDir 'scripts\install-muse-devtools.ps1'
    if (-not (Test-Path -LiteralPath $installer -PathType Leaf)) { throw 'cloned repo has no scripts/install-muse-devtools.ps1' }
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    # Keep the installer output: swallowing it made a real failure (hook path bug) hard to diagnose.
    $installLog = Join-Path $tmpRoot 'clean-clone-install.log'
    & powershell -NoProfile -ExecutionPolicy Bypass -File $installer 2>&1 | Tee-Object -FilePath $installLog | Out-Null
    $installExit = $LASTEXITCODE
    $ErrorActionPreference = $previous
    if ($installExit -ne 0) {
        $tail = if (Test-Path -LiteralPath $installLog) { (Get-Content -LiteralPath $installLog -Tail 12) -join [Environment]::NewLine } else { '(no installer log)' }
        throw ("install-muse-devtools.ps1 failed (exit={0}) in the fresh clone. Tail of {1}:`n{2}" -f $installExit, $installLog, $tail)
    }
    Write-Step 'install-devtools' 'passed' ''

    if ($SkipGates) {
        Write-Step 'gates' 'skipped' '-SkipGates'
    } else {
        foreach ($gate in @(
            @{ Script = 'preflight-muse.ps1'; Args = @() },
            # run-gate.ps1 is the GATE ENTRY: it loads the MSVC (VsDevCmd) and JAVA_HOME environment
            # before running verify-muse. Calling verify-muse.ps1 directly skips that setup, and cargo
            # then rejects its arguments (printing its help text) -- a false failure that says nothing
            # about the clone. The gate entry is what a fresh user actually runs.
            @{ Script = 'run-gate.ps1';       Args = @() },
            @{ Script = 'e2e-muse.ps1';       Args = @('-OfflineOnly') }
        )) {
            $gatePath = Join-Path (Join-Path $cloneDir 'scripts') $gate.Script
            if (-not (Test-Path -LiteralPath $gatePath -PathType Leaf)) { throw ("cloned repo has no scripts/{0}" -f $gate.Script) }
            $previous = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            # Run the gate **from inside the clone**: the gate resolves some paths relative to the
            # current working directory, so running it from the invoking directory would point the
            # fresh clone checks at the ORIGINAL working tree (cargo then prints its help text and
            # exits non-zero -- a false failure that hides the real state of the clone).
            Push-Location -LiteralPath $cloneDir
            try {
                & powershell -NoProfile -ExecutionPolicy Bypass -File $gatePath @($gate.Args) -JavaHome $javaHome -Maven $maven 2>&1 | Out-Null
                $gateExit = $LASTEXITCODE
            } finally {
                Pop-Location
            }
            $ErrorActionPreference = $previous
            if ($gateExit -ne 0) {
                # Surface the failing STEP from inside the clone instead of a bare exit code: the
                # clone keeps its own verify-summary.json + per-step logs, so the real reason is
                # readable without guessing.
                $summaryPath = Join-Path $cloneDir 'artifacts\execution-logs\verify-summary.json'
                $detail = ''
                if (Test-Path -LiteralPath $summaryPath -PathType Leaf) {
                    try {
                        $summary = ([System.IO.File]::ReadAllText($summaryPath) | ConvertFrom-Json)
                        $bad = @($summary.steps | Where-Object { $_.exitCode -ne 0 })
                        foreach ($step in $bad) {
                            $detail += ("`n  failed step: {0}" -f $step.name)
                            $stepLog = Join-Path (Split-Path -Parent $summaryPath) $step.log
                            if (Test-Path -LiteralPath $stepLog -PathType Leaf) {
                                $detail += ("`n  tail: " + ((Get-Content -LiteralPath $stepLog -Tail 12) -join [Environment]::NewLine))
                            }
                        }
                    } catch {
                        $detail = ("`n  (could not parse the clone summary: " + $_.Exception.Message + ')')
                    }
                } else {
                    $detail = "`n  (the clone produced no verify-summary.json)"
                }
                throw ("gate {0} failed (exit={1}) in the fresh clone.{2}" -f $gate.Script, $gateExit, $detail)
            }
            Write-Step ("gate:" + $gate.Script) 'passed' ''
        }
    }
    Write-Step 'result' 'passed' 'a fresh clone installs its tools and passes every gate'
    exit 0
} catch {
    Write-Step 'result' 'failed' $_.Exception.Message
    exit 1
} finally {
    if (Test-Path -LiteralPath $cloneDir) {
        Remove-Item -LiteralPath $cloneDir -Recurse -Force -Confirm:$false
    }
}
