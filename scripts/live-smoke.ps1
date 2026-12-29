# Live end-to-end launch matrix against real Mojang / Fabric / Quilt / Forge /
# NeoForge infrastructure. Unlike scripts/smoke.ps1 (fully offline fixture
# server), this script downloads real game files into a separate home directory
# and launches the real Minecraft client, waits for its title-screen window and
# log markers, captures a screenshot, sends a graceful WM_CLOSE and verifies
# exit code 0, logs and playtime.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\live-smoke.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\live-smoke.ps1 -Only vanilla-1.21.1,fabric-1.21.1
#   powershell -ExecutionPolicy Bypass -File scripts\live-smoke.ps1 -SkipInstall -NoBuild
#
# Requirements: Windows with desktop session (for window screenshots), Python 3
# with Pillow for the helper scripts, network access to Mojang/Fabric/Quilt/
# Forge/NeoForge/Adoptium. Nothing is faked: if the real client fails to reach
# its title screen, this script fails.
param(
    [string]$HomeDir = (Join-Path $env:TEMP 'verdant-live'),
    [string]$Verdant = '',
    [string[]]$Only = @(),
    [string]$ShotsDir = '',
    [int]$ReadyTimeoutSec = 150,
    [switch]$SkipInstall,
    [switch]$NoBuild,
    [switch]$KeepOpen
)

. (Join-Path $PSScriptRoot 'env.ps1')
$ErrorActionPreference = 'Continue'
$root = $script:RepoRoot
$python = 'python'
$windowCtl = Join-Path $root 'scripts\window_ctl.py'
$shotTool = Join-Path $root 'scripts\shot_window.py'
if (-not $ShotsDir) { $ShotsDir = Join-Path $root 'artifacts\live' }
New-Item -ItemType Directory -Force -Path $HomeDir, $ShotsDir | Out-Null

if (-not $Verdant) {
    if (-not $NoBuild) {
        Write-Host '==> building CLI (debug)' -ForegroundColor Cyan
        & cargo build -p verdant-cli | Out-Host
        if ($LASTEXITCODE -ne 0) { Write-Host 'live-smoke: cargo build failed' -ForegroundColor Red; exit 1 }
    }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $Verdant = Join-Path $targetDir 'debug\verdant.exe'
    if (-not (Test-Path $Verdant)) { $Verdant = Join-Path $targetDir 'debug\verdant' }
}
if (-not (Test-Path $Verdant)) { Write-Host "live-smoke: CLI not found at $Verdant" -ForegroundColor Red; exit 1 }

# `Java` is the javaVersion.majorVersion from the Mojang profile; `Markers` are
# substrings that must appear in the captured process log before we accept the
# launch as successful. They are emitted by the actual loader/client.
$matrix = @(
    [pscustomobject]@{ Name = 'vanilla-1.21.1'; Instance = 'Live Vanilla 1.21.1'; Mc = '1.21.1'; Loader = 'vanilla'; LoaderVersion = ''; Java = 21; Title = '1\.21\.1'; Markers = @('Setting user: Tester', 'Sound engine started'); ContinueClick = $false }
    [pscustomobject]@{ Name = 'vanilla-26.4.1'; Instance = 'Live Vanilla 26.4.1'; Mc = '26.4.1'; Loader = 'vanilla'; LoaderVersion = ''; Java = 25; Title = '26\.4\.1'; Markers = @('Setting user: Tester', 'Sound engine started'); ContinueClick = $true }
    [pscustomobject]@{ Name = 'fabric-1.21.1'; Instance = 'Live fabric 1.21.1'; Mc = '1.21.1'; Loader = 'fabric'; LoaderVersion = ''; Java = 21; Title = '1\.21\.1'; Markers = @('with Fabric Loader', 'Sound engine started'); ContinueClick = $false }
    [pscustomobject]@{ Name = 'quilt-1.21.1'; Instance = 'Live quilt 1.21.1'; Mc = '1.21.1'; Loader = 'quilt'; LoaderVersion = ''; Java = 21; Title = '1\.21\.1'; Markers = @('Quilt Loader', 'Sound engine started'); ContinueClick = $false }
    [pscustomobject]@{ Name = 'forge-1.21.1'; Instance = 'Live forge 1.21.1'; Mc = '1.21.1'; Loader = 'forge'; LoaderVersion = '52.1.22'; Java = 21; Title = '1\.21\.1'; Markers = @('ModLauncher running', 'Sound engine started'); ContinueClick = $false }
    [pscustomobject]@{ Name = 'neoforge-1.21.1'; Instance = 'Live neoforge 1.21.1'; Mc = '1.21.1'; Loader = 'neoforge'; LoaderVersion = '21.1.268'; Java = 21; Title = '1\.21\.1'; Markers = @('ModLauncher running', 'Sound engine started'); ContinueClick = $false }
)
$Only = @($Only | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($Only.Count -gt 0) {
    $matrix = @($matrix | Where-Object { $Only -contains $_.Name })
}
if ($matrix.Count -eq 0) { Write-Host 'live-smoke: no matrix entries matched -Only' -ForegroundColor Red; exit 1 }

function Invoke-Verdant {
    param([string[]]$Arguments)
    $raw = & $Verdant --home $HomeDir @Arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    $obj = $null
    try {
        if ($raw.Trim() -eq '[]') { $obj = @() }
        elseif ($raw.Trim()) { $obj = $raw | ConvertFrom-Json }
    } catch { }
    return [pscustomobject]@{ Code = $code; Raw = $raw; Json = $obj }
}

function Get-LogsText([string]$InstanceId) {
    $resp = Invoke-Verdant @('instance', 'logs', $InstanceId, '--tail', '1200')
    $text = ''
    if ($resp.Code -eq 0 -and $resp.Json) {
        $text = (($resp.Json.lines | ForEach-Object { $_.message }) -join "`n")
    }
    # NeoForge's log4j configuration takes over logging once the game starts and
    # stops writing to the console we pipe, so loaders' startup lines are in the
    # launcher hub log while the later client lines ("Sound engine started",
    # "Stopping!") are only in the client's own logs/latest.log. Merge both.
    $latest = Join-Path (Join-Path $HomeDir "instances\$InstanceId\.minecraft\logs") 'latest.log'
    if (Test-Path $latest) {
        $text += "`n" + (Get-Content -Path $latest -Tail 400 -Encoding UTF8 | Out-String)
    }
    return $text
}

function Get-MinecraftWindows {
    $raw = & $python $windowCtl find --title 'Minecraft' 2>$null
    if ($LASTEXITCODE -ne 0) { return @() }
    $parsed = $raw | Out-String | ConvertFrom-Json
    return @($parsed.windows)
}

# Make sure an offline account exists (offline launches only; real Microsoft
# accounts are exercised separately).
$accounts = Invoke-Verdant @('account', 'list')
$hasOffline = $false
if ($accounts.Code -eq 0 -and $null -ne $accounts.Json) { $hasOffline = @($accounts.Json | Where-Object { $_.kind -eq 'offline' }).Count -gt 0 }
if (-not $hasOffline) {
    $created = Invoke-Verdant @('account', 'add-offline', '--username', 'Tester')
    if ($created.Code -ne 0) { Write-Host "live-smoke: could not create offline account: $($created.Raw)" -ForegroundColor Red; exit 1 }
}

$stale = Get-MinecraftWindows
if ($stale.Count -gt 0) {
    Write-Host "live-smoke: a Minecraft window is already open ($($stale[0].title)); close it first" -ForegroundColor Red
    exit 1
}

$results = New-Object System.Collections.Generic.List[object]
$overall = 0
$runsDir = Join-Path $ShotsDir 'runs'
New-Item -ItemType Directory -Force -Path $runsDir | Out-Null

foreach ($entry in $matrix) {
    $started = Get-Date
    $res = [ordered]@{
        name = $entry.Name; instance = $entry.Instance; mc_version = $entry.Mc; loader = $entry.Loader
        ok = $false; stage = 'init'; shot = $null; title_shot = $null; loaders = $null
        install_seconds = $null; launch_seconds = $null; exit_code = $null; markers = @(); note = $null
    }
    Write-Host "==> $($entry.Name): ensure instance '$($entry.Instance)'" -ForegroundColor Cyan
    try {
        $list = Invoke-Verdant @('instance', 'list')
        if ($list.Code -ne 0 -or $null -eq $list.Json) { throw "instance list failed: $($list.Raw)" }
        $inst = @($list.Json | Where-Object { $_.name -eq $entry.Instance }) | Select-Object -First 1
        if (-not $inst) {
            $createArgs = @('instance', 'create', '--name', $entry.Instance, '--mc-version', $entry.Mc, '--loader', $entry.Loader, '--max-memory-mb', '2048')
            if ($entry.LoaderVersion) { $createArgs += @('--loader-version', $entry.LoaderVersion) }
            $created = Invoke-Verdant $createArgs
            if ($created.Code -ne 0 -or -not $created.Json.id) { throw "instance create failed: $($created.Raw)" }
            $inst = $created.Json
        }
        $id = $inst.id
        $res.instance_id = $id

        $res.stage = 'install'
        if (-not $SkipInstall) {
            $t0 = Get-Date
            $install = Invoke-Verdant @('instance', 'install', $id)
            $res.install_seconds = [math]::Round(((Get-Date) - $t0).TotalSeconds, 1)
            if ($install.Code -ne 0 -or -not $install.Json) { throw "install failed: $($install.Raw)" }
            $prep = $install.Json
            $res.loaders = [ordered]@{ leaf = $prep.leaf_profile; java_major = $prep.java_major; classpath = @($prep.classpath).Count; assets_index = $prep.assets_index }
            if ($prep.java_major -ne $entry.Java) { throw "expected Java $($entry.Java), prepared profile says $($prep.java_major)" }
        }

        $showBefore = Invoke-Verdant @('instance', 'show', $id)
        $playBefore = if ($showBefore.Json) { [int64]$showBefore.Json.total_play_ms } else { 0 }
        # First launch of a fresh game dir shows the accessibility onboarding
        # screen; Minecraft writes options.txt after it is dismissed. Clicking
        # "Continue" at (432,452) when no options.txt exists advances to the
        # title screen. On 1.21.1 title layouts that point is below "Quit Game".
        $gameDirPath = Join-Path $HomeDir "instances\$id\.minecraft"
        $needsOnboarding = -not (Test-Path (Join-Path $gameDirPath 'options.txt'))

        $res.stage = 'launch'
        $outFile = Join-Path $runsDir "$($entry.Name).out"
        $errFile = Join-Path $runsDir "$($entry.Name).err"
        Remove-Item -Force -ErrorAction SilentlyContinue $outFile, $errFile
        $proc = Start-Process -FilePath $Verdant -ArgumentList @('--home', $HomeDir, 'instance', 'launch', $id) `
            -RedirectStandardOutput $outFile -RedirectStandardError $errFile -PassThru -WindowStyle Hidden
        $launchStart = Get-Date
        $deadline = $launchStart.AddSeconds($ReadyTimeoutSec)
        $window = $null
        while ((Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 1500
            $proc.Refresh()
            if ($proc.HasExited) { break }
            $cand = Get-MinecraftWindows | Where-Object { $_.title -match $entry.Title } | Select-Object -First 1
            if ($cand) { $window = $cand; break }
        }
        if (-not $window) {
            $stderrTail = if (Test-Path $errFile) { (Get-Content $errFile -Tail 25) -join "`n" } else { '' }
            $logTail = (Get-LogsText $id) -split "`n" | Select-Object -Last 25
            throw "real client window did not appear within $ReadyTimeoutSec s (exited=$($proc.HasExited))`n--- stderr tail ---`n$stderrTail`n--- log tail ---`n$($logTail -join "`n")"
        }
        $res.launch_seconds = [math]::Round(((Get-Date) - $launchStart).TotalSeconds, 1)
        $res.stage = 'wait-markers'

        # Wait for loader/client markers in the persisted log stream. The window
        # appears while the client is still on its loading overlay, so markers
        # (sound engine + resource reload) come first and screenshots after.
        $markersOk = $false
        $logsText = ''
        $markDeadline = (Get-Date).AddSeconds(90)
        while ((Get-Date) -lt $markDeadline) {
            $proc.Refresh()
            if ($proc.HasExited) { break }
            $logsText = Get-LogsText $id
            $missing = @($entry.Markers | Where-Object { $logsText -notmatch [regex]::Escape($_) })
            if ($missing.Count -eq 0) { $markersOk = $true; break }
            Start-Sleep -Milliseconds 1500
        }
        $missingMarkers = @($entry.Markers | Where-Object { $logsText -notmatch [regex]::Escape($_) })
        $res.markers = @($entry.Markers | Where-Object { $logsText -match [regex]::Escape($_) })
        if (-not $markersOk) {
            $logTail = ($logsText -split "`n" | Where-Object { $_.Trim() } | Select-Object -Last 15) -join ' | '
            throw "missing log markers: $($missingMarkers -join ', '); log tail: $logTail"
        }

        # Let the main menu finish painting over the loading overlay.
        $settle = 3
        if ($entry.Loader -eq 'forge' -or $entry.Loader -eq 'neoforge') { $settle = 5 }
        Start-Sleep -Seconds $settle
        $res.stage = 'screenshot'
        $shotPath = Join-Path $ShotsDir "$($entry.Name)-start.png"
        & $python $shotTool --title 'Minecraft' --out $shotPath | Out-Null
        if ($needsOnboarding) {
            # First launch of a fresh game directory: dismiss the accessibility
            # onboarding ("Continue" at client 432,452) so the final screenshot
            # shows the real title screen.
            & $python $windowCtl click --title 'Minecraft' --x 432 --y 452 | Out-Null
            Start-Sleep -Seconds 4
        }
        $shotPath = Join-Path $ShotsDir "$($entry.Name).png"
        & $python $shotTool --title 'Minecraft' --out $shotPath | Out-Null
        $res.shot = $shotPath

        if ($KeepOpen) {
            $res.ok = $true; $res.stage = 'kept-open'; $res.note = 'window left open by -KeepOpen'
            Write-Host "  window left open (pid $($window.pid))" -ForegroundColor Yellow
        } else {
            $res.stage = 'close'
            & $python $windowCtl close --title 'Minecraft' --wait 40 | Out-Null
            $closeCode = $LASTEXITCODE
            try { Wait-Process -Id $proc.Id -Timeout 45 -ErrorAction SilentlyContinue } catch { }
            $proc.Refresh()
            $launchJson = $null
            if (Test-Path $outFile) { try { $launchJson = (Get-Content $outFile -Raw) | ConvertFrom-Json } catch { } }
            if (-not $proc.HasExited) { throw "launcher did not finish after window close (closeCode=$closeCode)" }
            if (-not $launchJson) { throw "launcher produced no exit JSON; stderr: $((Get-Content $errFile -Tail 15) -join ' | ')" }
            $res.exit_code = $launchJson.exit.code
            $res.exit_success = $launchJson.exit.success
            $res.elapsed_ms = $launchJson.exit.elapsed_ms
            if ($closeCode -ne 0) { throw "window did not close cleanly (closeCode=$closeCode)" }
            if (-not $launchJson.exit.success -or $launchJson.exit.code -ne 0) { throw "game exited with code $($launchJson.exit.code) (success=$($launchJson.exit.success))" }
            $finalLogs = Get-LogsText $id
            if ($finalLogs -notmatch 'Stopping!') { throw 'log stream has no Stopping! line' }
            $showAfter = Invoke-Verdant @('instance', 'show', $id)
            $playAfter = if ($showAfter.Json) { [int64]$showAfter.Json.total_play_ms } else { 0 }
            $res.playtime_delta_ms = $playAfter - $playBefore
            if ($playAfter -le $playBefore) { throw 'playtime was not recorded' }
            $res.seconds = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
            $res.ok = $true; $res.stage = 'done'
        }
    } catch {
        $res.note = "$($_.Exception.Message)"
        $res.stage = "failed: $($res.stage)"
        $overall++
        Write-Host "  FAILED: $($res.note)" -ForegroundColor Red
        if (-not $KeepOpen) {
            & $python $windowCtl close --title 'Minecraft' --wait 15 2>$null | Out-Null
            try { if ($proc -and -not $proc.HasExited) { Wait-Process -Id $proc.Id -Timeout 20 -ErrorAction SilentlyContinue } } catch { }
        }
    }
    $results.Add([pscustomobject]$res)
    $status = if ($res.ok) { 'ok' } else { 'FAIL' }
    $color = if ($res.ok) { 'Green' } else { 'Red' }
    Write-Host "  $status $($entry.Name) stage=$($res.stage) launch=$($res.launch_seconds)s shot=$($res.shot)" -ForegroundColor $color
}

$summaryPath = Join-Path $ShotsDir 'live-summary.json'
($results | ConvertTo-Json -Depth 6) | Set-Content -Path $summaryPath -Encoding UTF8
Write-Host "`n==> live launch summary (saved to $summaryPath)" -ForegroundColor Cyan
$results | Select-Object name, @{n = 'ok'; e = { $_.ok } }, @{n = 'java'; e = { $_.loaders.java_major } }, @{n = 'classpath'; e = { $_.loaders.classpath } }, install_seconds, launch_seconds, exit_code, markers, note |
    Format-Table -AutoSize | Out-String -Width 220 | Write-Host
if ($overall -gt 0) { Write-Host "live-smoke: $overall entr(y/ies) failed" -ForegroundColor Red; exit 1 }
Write-Host 'live-smoke: all entries passed' -ForegroundColor Green
exit 0
