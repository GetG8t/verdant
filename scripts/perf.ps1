# Memory/throughput measurements. Examples:
#   scripts\perf.ps1                         # CLI benchmark only
#   scripts\perf.ps1 -Gui                    # + idle RSS/CPU of the desktop app process tree
#   scripts\perf.ps1 -Gui -UiExe path\to\verdant-ui.exe
param(
    [int]$Rounds = 3,
    [int]$SizeMb = 16,
    [switch]$Gui,
    [string]$UiExe = '',
    [string]$CliExe = '',
    [int]$HoldSeconds = 8
)

. (Join-Path $PSScriptRoot 'env.ps1')
$root = $script:RepoRoot
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
if (-not $CliExe) {
    foreach ($profile in 'release','debug') {
        $candidate = Join-Path $targetDir "$profile\verdant.exe"
        if (Test-Path $candidate) { $CliExe = $candidate; break }
    }
}
if (-not $CliExe -or -not (Test-Path $CliExe)) { Write-Host 'CLI binary not found; build with cargo build -p verdant-cli'; exit 1 }

$report = [ordered]@{}
Write-Host '==> CLI bench (extract + sha512, RSS of the CLI process)' -ForegroundColor Cyan
$benchRaw = & $CliExe bench --rounds $Rounds --size-mb $SizeMb | Out-String
if ($LASTEXITCODE -ne 0) { Write-Host $benchRaw; exit 1 }
$report.cli_bench = ($benchRaw | ConvertFrom-Json)

function Get-Tree([int]$RootPid) {
    $all = Get-CimInstance Win32_Process
    $seen = New-Object System.Collections.Generic.HashSet[int]
    $queue = New-Object System.Collections.Generic.Queue[int]
    $queue.Enqueue($RootPid)
    while ($queue.Count -gt 0) {
        $pidNow = $queue.Dequeue()
        if (-not $seen.Add($pidNow)) { continue }
        foreach ($child in ($all | Where-Object { $_.ParentProcessId -eq $pidNow })) { $queue.Enqueue([int]$child.ProcessId) }
    }
    return @($seen)
}

if ($Gui) {
    if (-not $UiExe) {
        foreach ($profile in 'release','debug') {
            $candidate = Join-Path $targetDir "$profile\verdant-ui.exe"
            if (Test-Path $candidate) { $UiExe = $candidate; break }
        }
    }
    if (-not $UiExe -or -not (Test-Path $UiExe)) { Write-Host 'UI binary not found; build with cargo build -p verdant-ui'; exit 1 }
    Write-Host "==> GUI idle measurement: $UiExe" -ForegroundColor Cyan
    $homeDir = Join-Path $env:TEMP 'verdant-perf-gui-home'
    if (Test-Path $homeDir) { Remove-Item -Recurse -Force $homeDir -ErrorAction SilentlyContinue }
    $oldHome = $env:VERDANT_HOME
    $env:VERDANT_HOME = $homeDir
    $proc = Start-Process -FilePath $UiExe -PassThru
    try {
        Start-Sleep -Seconds $HoldSeconds
        if ($proc.HasExited) { throw "UI exited early with code $($proc.ExitCode)" }
        $tree = Get-Tree $proc.Id
        $processes = Get-Process -Id $tree -ErrorAction SilentlyContinue
        $ws1 = ($processes | Measure-Object -Property WorkingSet64 -Sum).Sum
        $cpu1 = ($processes | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
        $cpus = [Environment]::ProcessorCount
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds 5
        $tree2 = Get-Tree $proc.Id
        $processes2 = Get-Process -Id $tree2 -ErrorAction SilentlyContinue
        $cpu2 = ($processes2 | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
        $sw.Stop()
        $cpuPct = [math]::Round((($cpu2 - $cpu1) / ($sw.Elapsed.TotalMilliseconds * $cpus)) * 100, 2)
        $treeData = @()
        foreach ($p in $processes2) {
            $treeData += [ordered]@{
                pid = $p.Id
                name = $p.ProcessName
                working_set_mb = [math]::Round($p.WorkingSet64 / 1MB, 2)
                private_mb = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
            }
        }
        $report.gui_idle = [ordered]@{
            exe = $UiExe
            home = $homeDir
            pid = $proc.Id
            tree_process_count = @($tree2).Count
            tree_working_set_mb = [math]::Round($ws1 / 1MB, 2)
            tree_private_mb = [math]::Round((($processes2 | Measure-Object -Property PrivateMemorySize64 -Sum).Sum) / 1MB, 2)
            launcher_working_set_mb = [math]::Round(($processes2 | Where-Object { $_.Id -eq $proc.Id } | Select-Object -First 1).WorkingSet64 / 1MB, 2)
            idle_cpu_percent = $cpuPct
            processes = $treeData
        }
    } finally {
        # Stop the whole process tree (children first).
        $tree = Get-Tree $proc.Id
        [array]::Reverse($tree)
        foreach ($pidToKill in $tree) { Stop-Process -Id $pidToKill -Force -ErrorAction SilentlyContinue }
        $env:VERDANT_HOME = $oldHome
    }
}

$outPath = Join-Path $env:TEMP 'verdant-perf.json'
$report | ConvertTo-Json -Depth 8 | Tee-Object -FilePath $outPath
