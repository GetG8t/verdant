# Full local self-check: Rust fmt/check/clippy/tests + UI typecheck/build/tests/lint (+ optional smoke).
param(
    [switch]$WithSmoke,
    [switch]$SkipUi,
    [switch]$SkipRust
)

. (Join-Path $PSScriptRoot 'env.ps1')
$ErrorActionPreference = 'Continue'
$root = $script:RepoRoot
Push-Location $root
$results = New-Object System.Collections.Generic.List[object]

function Invoke-Step {
    param([string]$Name, [scriptblock]$Body)
    Write-Host "==> $Name" -ForegroundColor Cyan
    $started = Get-Date
    try {
        & $Body
        $code = $LASTEXITCODE
        if ($null -eq $code) { $code = 0 }
    } catch {
        Write-Host $_ -ForegroundColor Red
        $code = 1
    }
    $elapsed = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
    $results.Add([pscustomobject]@{ Step = $Name; Exit = $code; Seconds = $elapsed })
    if ($code -ne 0) { Write-Host "FAILED: $Name (exit $code)" -ForegroundColor Red }
    else { Write-Host "ok: $Name (${elapsed}s)" -ForegroundColor Green }
}

try {
    if (-not $SkipRust) {
        Invoke-Step 'cargo fmt --check' { cargo fmt --all -- --check }
        Invoke-Step 'cargo check --workspace --all-targets' { cargo check --workspace --all-targets }
        Invoke-Step 'cargo clippy -D warnings' { cargo clippy --workspace --all-targets -- -D warnings }
        Invoke-Step 'cargo test --workspace --all-targets' { cargo test --workspace --all-targets }
    }
    if (-not $SkipUi) {
        Invoke-Step 'ui typecheck' { npm --prefix ui run typecheck }
        Invoke-Step 'ui build' { npm --prefix ui run build }
        Invoke-Step 'ui test' { npm --prefix ui test }
        Invoke-Step 'ui lint' { npm --prefix ui run lint }
    }
    if ($WithSmoke) {
        Invoke-Step 'smoke (fixture end-to-end)' { & (Join-Path $root 'scripts\smoke.ps1') }
    }
} finally {
    Pop-Location
}

$results | Format-Table -AutoSize
$failed = @($results | Where-Object { $_.Exit -ne 0 })
if ($failed.Count -gt 0) {
    Write-Host "$($failed.Count) step(s) failed." -ForegroundColor Red
    exit 1
}
Write-Host 'All checks passed.' -ForegroundColor Green
exit 0
