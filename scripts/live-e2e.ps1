# Live end-to-end checks against real services (complementary to the fixture
# scripts smoke.ps1 / check.ps1, which stay deterministic and offline):
#   1. Modrinth public API: search + project versions
#   2. Real `.mrpack` install (real Modrinth files) into a live Fabric instance
#   3. CurseForge without a key: friendly refusal (search / files)
#   4. Real Tauri UI: Play -> logs -> Minecraft title screen -> graceful close
#      -> playtime + exit_code, then delete the client jar -> `instance repair`
#      must restore it (unless -NoUi / -NoLaunch)
#   5. Optional account checks when credentials exist (see README):
#      - CURSEFORGE_API_KEY / CF_API_KEY or a key saved in Settings -> "test_curseforge"
#      - VERDANT_MS_CLIENT_ID or a client id saved in Settings -> "test_microsoft_client_id"
#
# Usage:
#   powershell -File scripts\live-e2e.ps1 -HomeDir <dir> [-CdpPort 9226] [-NoUi]
param(
    [string]$HomeDir,
    [string]$UiExe = '',
    [string]$CliExe = '',
    [ValidateRange(1024, 65535)][int]$CdpPort = 9222,
    [switch]$NoUi,
    [switch]$NoLaunch
)

. (Join-Path $PSScriptRoot 'env.ps1')
$ErrorActionPreference = 'Continue'
$root = $script:RepoRoot
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
if (-not $CliExe) { $CliExe = Join-Path $targetDir 'release\verdant.exe' }
if (-not (Test-Path $CliExe)) { Write-Host "CLI not found: $CliExe"; exit 1 }
if (-not $HomeDir) { $HomeDir = Join-Path $env:TEMP 'verdant-live-e2e' }
New-Item -ItemType Directory -Force -Path $HomeDir | Out-Null
$artifacts = Join-Path $root 'artifacts\live'
New-Item -ItemType Directory -Force -Path $artifacts | Out-Null
$results = [ordered]@{ home = $HomeDir; started = (Get-Date -Format o); checks = @() }
$failed = 0

function Record([string]$Name, [bool]$Ok, [string]$Detail) {
    $script:results.checks += [ordered]@{ name = $Name; ok = $Ok; detail = $Detail }
    $tag = if ($Ok) { 'PASS' } else { 'FAIL' }
    $color = if ($Ok) { 'Green' } else { 'Red' }
    Write-Host ("[{0}] {1}: {2}" -f $tag, $Name, $Detail) -ForegroundColor $color
    if (-not $Ok) { $script:failed++ }
}

function Run([string[]]$CliArgs) {
    # Merge stderr: failures print `error: <message>` there and nothing on stdout.
    $out = & $CliExe --home $HomeDir @CliArgs 2>&1 | Out-String
    $code = $LASTEXITCODE
    $json = $null
    try { $json = $out | ConvertFrom-Json } catch { }
    # ConvertFrom-Json (PS 5.1) can emit the top-level JSON array as one element.
    if ($json -is [array] -and $json.Count -eq 1 -and $json[0] -is [array]) { $json = $json[0] }
    return @{ code = $code; raw = $out; json = $json }
}

Write-Host "==> launcher home: $HomeDir" -ForegroundColor Cyan

# 1. Modrinth live search -----------------------------------------------------
$search = Run @('browse','search','--provider','modrinth','--query','sodium','--mc-version','1.21.1','--loader','fabric','--limit','5')
$hits = @($search.json.hits)
$sodium = @($hits | Where-Object { $_.slug -eq 'sodium' }) | Select-Object -First 1
$searchDetail = if ($search.code -eq 0 -and $hits.Count -ge 1) { "$($hits.Count) hits; first: $($hits[0].title) ($($hits[0].project_id)); downloads: $($hits[0].downloads)" } else { "exit $($search.code): $($search.raw.Trim())" }
Record 'modrinth search (live)' ($search.code -eq 0 -and $hits.Count -ge 1 -and $null -ne $sodium) $searchDetail

# 2. Real `.mrpack` install ---------------------------------------------------
$mrpack = Join-Path $artifacts 'live-e2e-sodium.mrpack'
try {
    # Pick the newest 1.21.1 + fabric version of Sodium from the live API and
    # wrap it in a real Modrinth pack (format 1.0) to exercise the `.mrpack` path.
    # Invoke-RestMethod parses JSON itself: piping Invoke-WebRequest.Content to
    # ConvertFrom-Json in PowerShell 5.1 turns an array into one string.
    # PS 5.1's Invoke-RestMethod enumerates JSON arrays onto the pipeline, so a
    # parenthesised call collapses the list into one object/array-of-fields.
    # Assigning first keeps the array intact; `,` stops pipeline unrolling.
    $doc = Invoke-RestMethod -UseBasicParsing 'https://api.modrinth.com/v2/project/AANobbMI/version?loaders=%5B%22fabric%22%5D&game_versions=%5B%221.21.1%22%5D' -TimeoutSec 30
    $vers = @($doc)
    $ver = $vers[0]
    if ($null -eq $ver) { throw 'no 1.21.1 fabric version returned by Modrinth' }
    $files = @($ver.files)
    $file = $files | Where-Object { $_.primary } | Select-Object -First 1
    if ($null -eq $file) { $file = $files[0] }
    $index = @{
        formatVersion = 1; game = 'minecraft'; versionId = $ver.version_number; name = "Live Sodium $($ver.version_number)"
        dependencies = @{ minecraft = '1.21.1'; 'fabric-loader' = '0.16.10' }
        files = @(@{ path = "mods/$($file.filename)"; hashes = @{ sha1 = $file.hashes.sha1; sha512 = $file.hashes.sha512 }; env = @{ client = 'required'; server = 'required' }; downloads = @($file.url); fileSize = $file.size })
    } | ConvertTo-Json -Depth 8
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    if (Test-Path $mrpack) { Remove-Item -Force $mrpack }
    $zip = [System.IO.Compression.ZipFile]::Open($mrpack, 'Create')
    try {
        $entry = $zip.CreateEntry('modrinth.index.json')
        $w = New-Object System.IO.StreamWriter($entry.Open(), (New-Object System.Text.UTF8Encoding($false)))
        $w.Write($index); $w.Flush(); $w.Close()
    } finally { $zip.Dispose() }
    Record 'mrpack built from live Modrinth version' $true "$($file.filename) ($($file.size) bytes, sha1 $($file.hashes.sha1.Substring(0,12))...)"
} catch { Record 'mrpack built from live Modrinth version' $false $_.Exception.Message }

$target = @()
if (Test-Path $mrpack) {
    $insts = Run @('instance','list')
    $fabric = @($insts.json | Where-Object { $_.loader -eq 'fabric' -and $_.mc_version -eq '1.21.1' }) | Select-Object -First 1
    if ($null -eq $fabric) {
        $created = Run @('instance','create','--name','Live E2E 1.21.1','--mc-version','1.21.1','--loader','fabric','--loader-version','0.16.10')
        $fabric = $created.json
    }
    if ($null -eq $fabric -or -not $fabric.id) { Record 'mrpack install' $false "could not create Fabric instance: $($insts.raw)" }
    else {
        $accts = @((Run @('account','list')).json)
        if (-not @($accts | Where-Object { $_.kind -eq 'offline' })) { [void](Run @('account','add-offline','--username','E2E')) }
        $add = Run @('instance','add-content',$fabric.id,'--pack',$mrpack)
        $installed = @($add.json.installed)
        $manual = @($add.json.manual)
        $ok = $add.code -eq 0 -and $installed.Count -ge 1 -and $manual.Count -eq 0
        $installDetail = if ($add.code -eq 0) { "installed: $($installed | ForEach-Object { "$($_.name) [$($_.kind)]" }); manual: $($manual.Count)" } else { "exit $($add.code): $($add.raw.Trim())" }
        Record 'mrpack install (live download + hash verify)' $ok $installDetail
        if ($ok) {
            $content = @((Run @('instance','list-content',$fabric.id)).json)
            Record 'installed content visible in instance' ($content.Count -ge 1 -and @($content | Where-Object { $_.provider -eq 'modrinth' }).Count -ge 1) ("$($content.Count) item(s), provider modrinth")
            $target = @($fabric.id)
        }
    }
}

# 3. CurseForge without an API key --------------------------------------------
if ($NoUi) {
    $cf = Run @('browse','search','--provider','curseforge','--query','jei','--limit','3')
    $cfText = $cf.raw
    if ($cf.json -and $cf.json.message) { $cfText = [string]$cf.json.message }
    $noKey = $cf.code -ne 0 -and ($cfText -match 'CurseForge API key is not configured')
    $cfDetail = if ($noKey) { ($cfText.Trim() -replace '\s+', ' ') } else { "exit $($cf.code): $($cf.raw.Trim())" }
    Record 'curseforge missing key error (CLI)' $noKey $cfDetail
}

# 4. Real UI: Tauri IPC for integration tests + Play path -----------------------
if (-not $NoUi) {
    if (-not $UiExe) { $UiExe = Join-Path $targetDir 'release\verdant-ui.exe' }
    if (-not (Test-Path $UiExe)) { Record 'UI live checks' $false "UI binary not found: $UiExe" }
    else {
        $env:VERDANT_HOME = $HomeDir
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$CdpPort"
        $windowTitle = ''
        $ui = Start-Process -FilePath $UiExe -PassThru
        try {
            $ready = $false
            foreach ($i in 1..60) {
                Start-Sleep -Milliseconds 500
                try { $r = Invoke-WebRequest -UseBasicParsing "http://127.0.0.1:$CdpPort/json/list" -TimeoutSec 2; if ($r.StatusCode -eq 200) { $ready = $true; break } } catch { }
                if ($ui.HasExited) { break }
            }
            if (-not $ready) { Record 'UI live checks' $false "WebView2 CDP endpoint did not open on $CdpPort" }
            else {
                $py = @'
import json, sys, time, urllib.request, websocket
# Read the expression from a file as UTF-8: JS on stdin loses non-ASCII
# characters to the ANSI code page (PowerShell 5.1 pipes text, not UTF-8).
with open(sys.argv[1], encoding="utf-8-sig") as fh:
    expr = fh.read()
targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{int(sys.argv[2])}/json/list", timeout=5))
page = [t for t in targets if t.get("type") == "page"][0]
ws = websocket.create_connection(page["webSocketDebuggerUrl"], timeout=300, suppress_origin=True)
ws.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": expr, "awaitPromise": True, "returnByValue": True, "userGesture": True}}))
while True:
    data = json.loads(ws.recv())
    if data.get("id") == 1:
        res = data.get("result", {})
        if "exceptionDetails" in res:
            print("EXC " + json.dumps(res["exceptionDetails"], ensure_ascii=False)[:500]); sys.exit(1)
        v = res.get("result", {}).get("value")
        print(v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)); break
ws.close()
'@
                $jsFile = Join-Path $env:TEMP 'verdant-live-e2e-ui.js'
                $psFile = Join-Path $env:TEMP 'verdant-live-e2e-cdp.py'
                [IO.File]::WriteAllText($psFile, $py, (New-Object System.Text.UTF8Encoding($false)))
                $invoke = "window.__TAURI_INTERNALS__.invoke"
                $js = @"
(async () => {
  const cfg = await $invoke('bootstrap');
  const out = { config: { curseforge_configured: cfg.config.curseforge_configured, curseforge_source: cfg.config.curseforge_source, microsoft_client_configured: cfg.config.microsoft_client_configured, microsoft_client_source: cfg.config.microsoft_client_source } };
  out.curseforge_test = await $invoke('test_curseforge');
  out.microsoft_test = await $invoke('test_microsoft_client_id');
  return JSON.stringify(out);
})()
"@
                [IO.File]::WriteAllText($jsFile, $js, (New-Object System.Text.UTF8Encoding($false)))
                $raw = & python $psFile $jsFile $CdpPort 2>&1 | Out-String
                try {
                    $res = $raw | ConvertFrom-Json
                    if ($res.config.curseforge_configured) {
                        Record 'UI: test_curseforge (live key from env/keyring)' ([bool]$res.curseforge_test.ok) $res.curseforge_test.message
                    } else {
                        Record 'UI: test_curseforge without key' ($res.curseforge_test.ok -eq $false -and $res.curseforge_test.message -match 'Add a CurseForge API key') $res.curseforge_test.message
                    }
                    if ($res.config.microsoft_client_configured) {
                        Record 'UI: test_microsoft_client_id (live Azure client id)' ([bool]$res.microsoft_test.ok) $res.microsoft_test.message
                    } else {
                        Record 'UI: test_microsoft_client_id without id' ($res.microsoft_test.ok -eq $false -and $res.microsoft_test.message -match 'Add your Azure') $res.microsoft_test.message
                    }
                } catch { Record 'UI: integration tests via Tauri IPC' $false ($raw.Trim() -replace '\s+', ' ') }
                # Play path on a real instance, unless told otherwise.
                if (-not $NoLaunch) {
                    $player = ''
                    if ($target.Count -gt 0) { $player = $target[0] }
                    else {
                        $insts = Run @('instance','list')
                        $any = @($insts.json | Where-Object { $_.loader -eq 'fabric' -and $_.mc_version -eq '1.21.1' }) | Select-Object -First 1
                        if ($null -ne $any) { $player = $any.id }
                    }
                    if (-not $player) { Record 'UI: Play a real instance' $false 'no Fabric 1.21.1 instance in this home' }
                    else {
                        $before = Run @('instance','show',$player)
                        $beforeMs = if ($before.json) { [int64]$before.json.total_play_ms } else { 0 }
                        $js2 = @"
(async () => {
  location.hash = '#/instance/$player';
  await new Promise(r => setTimeout(r, 2500));
  const btn = [...document.querySelectorAll('.page button')].find(b => b.textContent.trim() === 'Play' && !b.disabled);
  if (!btn) return JSON.stringify({ error: 'Play button not found/enabled', hash: location.hash });
  btn.click();
  const logsHash = '#/instance/$player/logs';
  location.hash = logsHash;
  const deadline = Date.now() + 180000;
  let running = false, elite = 0, detail = '', sample = null;
  while (Date.now() < deadline) {
    await new Promise(r => setTimeout(r, 4000));
    if (location.hash !== logsHash) location.hash = logsHash;
    const text = document.querySelector('.content')?.innerText || '';
    let page = null;
    try { page = await window.__TAURI_INTERNALS__.invoke('list_logs', { instance_id: '$player', after_seq: 0 }); } catch (e) { detail = String(e); }
    const n = (page && page.lines) ? page.lines.length : 0;
    if (n > elite) elite = n;
    const isRunning = !!(page && page.running === true);
    const m = text.match(/Game exited with code (\S+)/);
    detail = 'lines=' + elite + ' running=' + isRunning + (m ? ' exited=' + m[1] : '');
    if (isRunning && elite >= 12) { running = true; sample = text.slice(0, 200); break; }
    if (m && elite >= 12) { running = true; sample = 'exited ' + m[1]; break; }
  }
  return JSON.stringify({ hash: location.hash, running, lines: elite, detail, sample });
})()
"@
                        [IO.File]::WriteAllText($jsFile, $js2, (New-Object System.Text.UTF8Encoding($false)))
                        $raw2 = & python $psFile $jsFile $CdpPort 2>&1 | Out-String
                        $play = $null
                        try { $play = $raw2 | ConvertFrom-Json } catch { }
                        if (($raw2 -match 'EXC ') -or ($null -eq $play)) {
                            if ($raw2 -match 'EXC ') { $play = $null; $raw2 = "The Play script could not run: it changes tabs itself. " + $raw2 }
                        }
                        if ($null -eq $play -or $play.error) {
                            $detail = $raw2.Trim() -replace '\s+', ' '
                            Record 'UI: Play a real instance' $false $detail.Substring(0, [Math]::Min(300, $detail.Length))
                        }
                        else {
                            Record 'UI: Play + live log stream (Logs tab)' ([bool]$play.running -and [int]$play.lines -ge 12 -and $play.hash -eq "#/instance/$player/logs") "hash=$($play.hash); $($play.detail)"
                            # The first log lines arrive well before the game window:
                            # wait until the real Minecraft window exists and its title
                            # screen finished loading, otherwise WM_CLOSE has nothing
                            # to target while the game is still starting.
                            $latestLog = Join-Path $HomeDir "instances\$player\.minecraft\logs\latest.log"
                            $windowTitle = ''
                            $titleReady = $false
                            $winDeadline = (Get-Date).AddSeconds(120)
                            while ((Get-Date) -lt $winDeadline) {
                                $wf = & python (Join-Path $root 'scripts\window_ctl.py') find --title Minecraft 2>$null | Out-String
                                if ($LASTEXITCODE -eq 0) {
                                    $wj = $null
                                    try { $wj = $wf | ConvertFrom-Json } catch { }
                                    if ($wj -and @($wj.windows).Count -gt 0) { $windowTitle = [string]@($wj.windows)[0].title }
                                    if ($windowTitle -and (Test-Path $latestLog)) {
                                        if (Select-String -Path $latestLog -Pattern 'minecraft:textures/atlas/gui.png-atlas' -Quiet) { $titleReady = $true; break }
                                    }
                                }
                                Start-Sleep -Milliseconds 1500
                            }
                            Record 'UI: Minecraft window reached the title screen' $titleReady "window='$windowTitle'"
                            # Graceful close: WM_CLOSE is the same request as clicking
                            # the title-bar X; Minecraft quits with exit code 0 and the
                            # job records it. If the window does not close in time, the
                            # test forces the process tree down (exit code becomes
                            # non-zero) so no game is left running.
                            $closeCode = 1
                            if ($windowTitle) {
                                $null = & python (Join-Path $root 'scripts\window_ctl.py') close --title Minecraft --wait 25 2>$null | Out-String
                                $closeCode = $LASTEXITCODE
                                if ($closeCode -ne 0) {
                                    $null = & python (Join-Path $root 'scripts\window_ctl.py') close --title Minecraft --wait 10 --force 2>$null | Out-String
                                    $closeCode = 9
                                }
                            }
                            $graceful = ($closeCode -eq 0)
                            $afterMs = $beforeMs
                            foreach ($k in 1..20) {
                                Start-Sleep -Seconds 3
                                $after = Run @('instance','show',$player)
                                $afterMs = if ($after.json) { [int64]$after.json.total_play_ms } else { 0 }
                                if ($afterMs -gt $beforeMs) { break }
                            }
                            Record 'Playtime persisted after close' ($afterMs -gt $beforeMs) "before=${beforeMs}ms after=${afterMs}ms (+$([math]::Round(($afterMs - $beforeMs) / 1000.0, 1))s); graceful WM_CLOSE=$graceful"
                            # The play session row records the exit code (0 = clean quit, non-zero = terminated).
                            $sess = & python -c "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); r=c.execute('select exit_code, ended_at from play_sessions where instance_id=? order by started_at desc limit 1',(sys.argv[2],)).fetchone(); print('%s %s' % (r[0], r[1]) if r else 'none none')" (Join-Path $HomeDir 'verdant.db') $player 2>$null | Out-String
                            $code = (($sess -replace '\s+', ' ').Trim().Split(' '))[0]
                            $codeOk = ($code -match '^-?\d+$')
                            Record 'Exit recorded by the play session' $codeOk "play_sessions.exit_code=$code ($(if ($graceful) { 'clean WM_CLOSE' } else { 'forced after WM_CLOSE timeout' }))"
                        }
                        if ($player) {
                            # Repair: delete the game's client jar and force a full
                            # re-verification; the launcher must re-download it and
                            # report a complete classpath again.
                            $instNow = Run @('instance','show',$player)
                            $mcVer = if ($instNow.json) { [string]$instNow.json.mc_version } else { '' }
                            $jar = Join-Path $HomeDir ("instances\{0}\.minecraft\versions\{1}\{1}.jar" -f $player, $mcVer)
                            if (Test-Path $jar) { (Get-Item $jar).IsReadOnly = $false; Remove-Item -Force $jar }
                            $gone = -not (Test-Path $jar)
                            $rep = Run @('instance','repair',$player)
                            $restored = Test-Path $jar
                            $cpCount = if ($rep.json -and $rep.json.classpath) { @($rep.json.classpath).Count } else { 0 }
                            $repOk = $gone -and $rep.code -eq 0 -and $restored -and $cpCount -ge 2
                            $repDetail = if ($rep.code -eq 0) { "client jar removed=$gone, restored=$restored (file $mcVer), classpath=$cpCount" } else { "exit $($rep.code): " + (($rep.raw.Trim() -replace '\s+', ' ')) }
                            Record 'Repair after deleting the client jar (re-verify + re-download)' $repOk $repDetail
                        }
                    }
                }
            }
        } finally {
            # Close a still-running test game first (so the launcher can record
            # the exit) and only then stop the launcher window.
            if ($windowTitle) {
                $null = & python (Join-Path $root 'scripts\window_ctl.py') close --title Minecraft --wait 5 --force 2>$null | Out-String
            }
            if ($ui -and -not $ui.HasExited) { Stop-Process -Id $ui.Id -Force -ErrorAction SilentlyContinue }
        }
    }
}

$results.failed = $failed
$results.finished = (Get-Date -Format o)
$outPath = Join-Path $artifacts 'live-e2e-summary.json'
$results | ConvertTo-Json -Depth 8 | Set-Content -Path $outPath -Encoding UTF8
Write-Host ""
Write-Host "==> live e2e summary: $outPath" -ForegroundColor Cyan
if ($failed -gt 0) { Write-Host "$failed check(s) failed" -ForegroundColor Red; exit 1 }
Write-Host 'live-e2e: all checks passed' -ForegroundColor Green
