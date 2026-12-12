param(
    [string]$JavaHome = 'D:\SoftWare\jdk\jdk-25.0.5.1+2',
    [string]$Maven = 'D:\workspace\apache-maven-3.9.9\bin\mvn.cmd'
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$logRoot = Join-Path $root 'artifacts\execution-logs'
New-Item -ItemType Directory -Force -Path $logRoot | Out-Null
$env:JAVA_HOME = $JavaHome
$steps = @()
function Invoke-Step {
    param(
        [string]$Name,
        [string]$FilePath,
        [string[]]$ArgumentList,
        [string]$WorkingDirectory
    )
    $started = (Get-Date).ToUniversalTime()
    $log = Join-Path $logRoot ($Name + '.log')
    Push-Location $WorkingDirectory
    $previousErrorAction = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        & $FilePath @ArgumentList 2>&1 | Tee-Object -FilePath $log
        $exitCode = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previousErrorAction
        Pop-Location
    }
    $record = [ordered]@{
        name = $Name
        exitCode = $exitCode
        log = $log
        startedAt = $started.ToString('o')
        endedAt = (Get-Date).ToUniversalTime().ToString('o')
    }
    $script:steps += $record
    if ($exitCode -ne 0) { throw "$Name failed with exit code $exitCode" }
}
try {
    # PRE-GATE report refresh: the acceptance report must already state the CURRENT gate step count
    # before the gate runs, otherwise check-local-acceptance-freshness (step 37) would fail against the
    # report that is only rewritten AFTER a successful run -- a deadlock (the report can never catch up,
    # because the run that would refresh it can never pass). The report takes its numbers from the
    # PREVIOUS run's artifacts and the step count from the current source, so refreshing it up front
    # always yields the right step count. The status still reflects the previous outcome and is only
    # compared as a note by the freshness check.
    $preReportLog = Join-Path $root 'artifacts\execution-logs\local-acceptance-report-preflight.log'
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'build-local-acceptance-report.ps1') 2>&1 |
        Tee-Object -FilePath $preReportLog | Out-Null
    if ($LASTEXITCODE -ne 0) { Write-Host ('warning: pre-gate acceptance report refresh failed (exit=' + $LASTEXITCODE + '), see ' + $preReportLog) }
    Invoke-Step -Name 'java-tests' -FilePath $Maven -ArgumentList @('-B', 'test') -WorkingDirectory (Join-Path $root 'server')
    Invoke-Step -Name 'rustfmt-check' -FilePath 'cargo' -ArgumentList @('fmt', '--all', '--', '--check') -WorkingDirectory $root
    Invoke-Step -Name 'desktop-rustfmt-check' -FilePath 'cargo' -ArgumentList @('fmt', '--all', '--', '--check') -WorkingDirectory (Join-Path $root 'apps\desktop')
    Invoke-Step -Name 'rust-clippy' -FilePath 'cargo' -ArgumentList @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings') -WorkingDirectory $root
    Invoke-Step -Name 'desktop-clippy' -FilePath 'cargo' -ArgumentList @('clippy', '--all-targets', '--', '-D', 'warnings') -WorkingDirectory (Join-Path $root 'apps\desktop')
    Invoke-Step -Name 'rust-tests' -FilePath 'cargo' -ArgumentList @('test', '--workspace') -WorkingDirectory $root
    Invoke-Step -Name 'desktop-check' -FilePath 'cargo' -ArgumentList @('check') -WorkingDirectory (Join-Path $root 'apps\desktop')
Invoke-Step -Name 'desktop-test' -FilePath 'cargo' -ArgumentList @('test', '--bin', 'hermitix-muse-desktop') -WorkingDirectory (Join-Path $root 'apps\desktop')
    Invoke-Step -Name 'java-package' -FilePath $Maven -ArgumentList @('-B', 'package') -WorkingDirectory (Join-Path $root 'server')
    Invoke-Step -Name 'desktop-build' -FilePath 'cargo' -ArgumentList @('build') -WorkingDirectory (Join-Path $root 'apps\desktop')
Invoke-Step -Name 'security-audit' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'security-audit.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'migration-defaults' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-migration-defaults.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'hardcoded-thresholds' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-hardcoded-thresholds.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'doc-sections' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-doc-sections.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'contract-uniqueness' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-contract-uniqueness.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'dangling-refs' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-dangling-refs.ps1'), '-Scope', 'archive') -WorkingDirectory $root
Invoke-Step -Name 'doc-sizes' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-doc-sizes.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'no-context-repeat' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-no-context-repeat.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'code-lines' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-code-lines.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'prototype-wiring' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-prototype-wiring.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'dry-run-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-dry-run-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'connection-retry-entry' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-connection-retry-entry.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'no-duplicate-draw' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-no-duplicate-draw.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'traceability-matrix' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-traceability-matrix.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'decision-package' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-decision-package.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'ps1-encoding' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-ps1-encoding.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'stage-summary-sections' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-stage-summary-sections.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'settings-key-count' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-settings-key-count.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'migration-immutability' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-migration-immutability.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'readme-claims' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-readme-claims.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'risk-register-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-risk-register-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'stage-gate-evidence' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-stage-gate-evidence.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'release-runbook-claims' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-release-runbook-claims.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'openapi-endpoint-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-openapi-endpoint-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'endpoint-test-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-endpoint-test-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-endpoint-usage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-endpoint-usage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'local-acceptance-freshness' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-local-acceptance-freshness.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'evaluation-plan-freshness' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-evaluation-plan-freshness.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'material-count-claims' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-material-count-claims.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'gate-scripts-documented' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-gate-scripts-documented.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'category-inventory-consistency' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-category-inventory-consistency.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'forbidden-material-fields' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-forbidden-material-fields.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'volume-index-accuracy' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-volume-index-accuracy.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'decision-package-freshness' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-decision-package-freshness.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'script-index-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-script-index-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'release-evidence-freshness' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-release-evidence-freshness.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'oracle-fixture-integrity' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-oracle-fixture-integrity.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'experiment-evidence-tracked' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-experiment-evidence-tracked.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'gate-step-count-claims' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-gate-step-count-claims.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'requirement-implementation-anchors' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-requirement-implementation-anchors.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'requirement-parent-consistency' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-requirement-parent-consistency.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'migration-version-claims' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-migration-version-claims.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'public-repo-sensitive-info' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-public-repo-sensitive-info.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'architecture-numeric-claims' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-architecture-numeric-claims.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'clear-filters-action' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-clear-filters-action.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-layout-redlines' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-layout-redlines.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'contract-field-consistency' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-contract-field-consistency.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'copy-template-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-copy-template-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'accessible-name-coverage' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-accessible-name-coverage.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'keyboard-reachability-redlines' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-keyboard-reachability-redlines.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'response-envelope-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-response-envelope-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'http-status-code-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-http-status-code-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'query-parameter-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-query-parameter-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'conditional-required-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-conditional-required-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'configurable-limit-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-configurable-limit-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'user-facing-message-hygiene' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-user-facing-message-hygiene.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'auth-contract-consistency' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-auth-contract-consistency.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'response-header-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-response-header-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-error-copy-hygiene' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-error-copy-hygiene.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'cli-error-json-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-cli-error-json-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'cli-exit-code-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-cli-exit-code-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'cli-stdout-contract' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-cli-stdout-contract.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'local-file-schema-version' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-local-file-schema-version.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'acceptance-report-robustness' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-acceptance-report-robustness.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'reject-grace-from-setting' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-reject-grace-from-setting.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'settings-key-inventory' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-settings-key-inventory.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'settings-effect-timing' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-settings-effect-timing.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'rollback-drill-shape' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-rollback-drill-shape.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-uses-server-limits' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-uses-server-limits.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'cli-help-no-hardcoded-ranges' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-cli-help-no-hardcoded-ranges.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'requirement-test-anchors' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-requirement-test-anchors.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-limits-ledger-honest' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-limits-ledger-honest.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'settings-consumer-column' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-settings-consumer-column.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-char-counter' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-char-counter.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'tag-filter-parity' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-tag-filter-parity.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'preference-selector-limits-parity' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-preference-selector-limits-parity.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-server-parity-table' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-server-parity-table.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'server-limit-keys-client-consumed' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-server-limit-keys-client-consumed.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'server-message-numbers-not-frozen' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-server-message-numbers-not-frozen.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-connection-env-defaults' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-connection-env-defaults.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-endpoints-exist-on-server' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-endpoints-exist-on-server.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-request-fields-match-server' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-request-fields-match-server.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-response-fields-exist-on-server' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-response-fields-exist-on-server.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'openapi-paths-match-server-routes' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-openapi-paths-match-server-routes.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'openapi-methods-match-server' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-openapi-methods-match-server.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'openapi-methods-match-server-layered' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-openapi-methods-match-server-layered.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'server-dispatch-matches-allowed-methods' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-server-dispatch-matches-allowed-methods.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-query-params-match-server' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-query-params-match-server.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-capabilities-wired-to-ui' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-capabilities-wired-to-ui.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'client-request-headers-match-server' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-client-request-headers-match-server.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'display-text-numbers-not-frozen' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-display-text-numbers-not-frozen.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'webui-static-serving' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-webui-static-serving.ps1')) -WorkingDirectory $root
Invoke-Step -Name 'webui-login-flow' -FilePath 'powershell' -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $PSScriptRoot 'check-webui-login-flow.ps1')) -WorkingDirectory $root
    $summary = [ordered]@{ status = 'passed'; stepCount = $steps.Count; steps = $steps } | ConvertTo-Json -Depth 6
    $summaryPath = Join-Path $root 'artifacts\execution-logs\verify-summary.json'
    $summary | Out-File -LiteralPath $summaryPath -Encoding utf8
    Write-Output $summary
    # Refresh the local acceptance report from THIS run's summary, so the report can never lag behind
    # the gate it describes. This is a closing action, not a gate step (the step list stays authoritative
    # in verify-muse.ps1 and the report is regenerated from the artifacts that already exist).
    $reportRefreshLog = Join-Path $root 'artifacts\execution-logs\local-acceptance-report-refresh.log'
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'build-local-acceptance-report.ps1') 2>&1 |
        Tee-Object -FilePath $reportRefreshLog | Out-Null
    if ($LASTEXITCODE -ne 0) { Write-Host ('warning: acceptance report refresh failed (exit=' + $LASTEXITCODE + '), see ' + $reportRefreshLog) }
    # Explicit success exit: without it the process exit code is whatever the LAST external command left
    # in $LASTEXITCODE (the report refresh above), so a fully green gate could still exit non-zero.
    exit 0
} catch {
    $failure = [ordered]@{ status = 'failed'; error = $_.Exception.Message; steps = $steps } | ConvertTo-Json -Depth 6
    $failure | Out-File -LiteralPath (Join-Path $root 'artifacts\execution-logs\verify-summary.json') -Encoding utf8
    Write-Output $failure
    throw
}
