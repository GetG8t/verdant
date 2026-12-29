# Deterministic end-to-end smoke test:
#   build CLI -> compile fake Minecraft client (Main.java) -> start fixture server
#   -> create instance -> offline account -> install Modrinth-like mod
#   -> prepare (libraries/natives/assets/Java) -> launch real `java` process
#   -> verify logs/playtime -> skin import -> clone -> export/import -> run bench.
# Requires JDK 21+ (javac + jar + java) on PATH.
param(
    [switch]$KeepArtifacts
)

. (Join-Path $PSScriptRoot 'env.ps1')
$ErrorActionPreference = 'Continue'
$root = $script:RepoRoot
Push-Location $root
$fixtureProc = $null
$artifacts = Join-Path $env:TEMP 'verdant-smoke'
New-Item -ItemType Directory -Force -Path $artifacts | Out-Null
$fixtureJar = Join-Path $artifacts 'fixture-client.jar'
$fixtureErr = Join-Path $artifacts 'fixture.err'
$fixtureOut = Join-Path $artifacts 'fixture.out'

function Fail([string]$Message) {
    Write-Host "SMOKE FAILED: $Message" -ForegroundColor Red
    exit 1
}

try {
    Write-Host '==> building CLI (debug)' -ForegroundColor Cyan
    & cargo build -p verdant-cli | Out-Host
    if ($LASTEXITCODE -ne 0) { Fail 'cargo build -p verdant-cli' }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $verdant = Join-Path $targetDir 'debug\verdant.exe'
    if (-not (Test-Path $verdant)) { $verdant = Join-Path $targetDir 'debug\verdant' }
    if (-not (Test-Path $verdant)) { Fail "CLI binary not found under $targetDir\debug" }

    Write-Host '==> compiling fixture client with javac --release 21' -ForegroundColor Cyan
    foreach ($tool in 'javac','jar','java') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { Fail "$tool not found on PATH (JDK 21+ required for smoke)" }
    }
    $classes = Join-Path $artifacts 'classes'
    if (Test-Path $classes) { Remove-Item -Recurse -Force $classes }
    New-Item -ItemType Directory -Force -Path $classes | Out-Null
    & javac --release 21 -d $classes (Join-Path $root 'crates\cli\fixtures\Main.java') 2>&1 | Out-Host
    if ($LASTEXITCODE -ne 0) { Fail 'javac fixture' }
    if (Test-Path $fixtureJar) { Remove-Item -Force $fixtureJar }
    & jar --create --file $fixtureJar --main-class net.minecraft.client.main.Main -C $classes . 2>&1 | Out-Host
    if ($LASTEXITCODE -ne 0) { Fail 'jar fixture' }

    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start(); $port = $listener.LocalEndpoint.Port; $listener.Stop()
    $base = "http://127.0.0.1:$port"

    Write-Host "==> starting fixture server on $base" -ForegroundColor Cyan
    $env:VERDANT_FIXTURE_CLIENT_JAR = $fixtureJar
    $fixtureProc = Start-Process -FilePath $verdant -ArgumentList 'dev','fixture-server','--port',"$port" `
        -RedirectStandardOutput $fixtureOut -RedirectStandardError $fixtureErr -PassThru -WindowStyle Hidden
    $healthy = $false
    for ($i = 0; $i -lt 60; $i++) {
        Start-Sleep -Milliseconds 150
        try {
            if ((Invoke-WebRequest -UseBasicParsing "$base/health" -TimeoutSec 2).Content -eq 'ok') { $healthy = $true; break }
        } catch { }
    }
    if (-not $healthy) { Fail "fixture server did not start (see $fixtureErr)" }

    $homeDir = Join-Path $artifacts 'home'
    if (Test-Path $homeDir) { Remove-Item -Recurse -Force $homeDir }
    $env:VERDANT_HOME = $homeDir
    $env:VERDANT_MOJANG_MANIFEST_URL = "$base/mc/version_manifest_v2.json"
    $env:VERDANT_FABRIC_META_URL = "$base/fabric"
    $env:VERDANT_QUILT_META_URL = "$base/quilt"
    $env:VERDANT_RESOURCES_BASE_URL = "$base/assets"
    $env:VERDANT_MODRINTH_BASE_URL = "$base/v2"

    $summary = [ordered]@{}

    Write-Host '==> create instance + offline account + install mod' -ForegroundColor Cyan
    $instance = (& $verdant instance create --name 'Smoke Fabric' --mc-version 1.21.1 --loader fabric --loader-version 0.16.10 --max-memory-mb 1024 | Out-String | ConvertFrom-Json)
    if (-not $instance.id) { Fail 'instance create returned no id' }
    $account = (& $verdant account add-offline --username Steve | Out-String | ConvertFrom-Json)
    if ($account.kind -ne 'offline' -or -not $account.active) { Fail 'offline account was not created as active/offline' }
    $added = (& $verdant instance add-content $instance.id --project proj1 --kind mod | Out-String | ConvertFrom-Json)
    if (@($added.installed).Count -ne 1) { Fail "expected 1 installed mod, got $(@($added.installed).Count); warnings: $($added.warnings -join '; ')" }
    $summary.instance_id = $instance.id
    $summary.account = "$($account.username) ($($account.kind))"

    Write-Host '==> prepare (metadata, Java, libraries, natives, assets)' -ForegroundColor Cyan
    $prepared = (& $verdant prepare $instance.id | Out-String | ConvertFrom-Json)
    if ($prepared.leaf_profile -ne 'fabric-loader-0.16.10-1.21.1') { Fail "unexpected leaf profile: $($prepared.leaf_profile)" }
    if ($prepared.java_major -ne 21) { Fail "unexpected java major: $($prepared.java_major)" }
    $summary.prepared = "$($prepared.leaf_profile), java $($prepared.java_major), classpath $($prepared.classpath.Count)"
    $gameDir = Join-Path $homeDir "instances\$($instance.id)\.minecraft"
    # Modern `:natives-*` artifacts stay on the classpath (libraries self-extract),
    # while legacy `downloads.classifiers` jars are extracted flat into natives/.
    $legacyNative = Join-Path $gameDir 'natives\fabric-loader-0.16.10-1.21.1\windows\x64\org\lwjgl\legacy\legacy.bin'
    if (-not (Test-Path $legacyNative)) { Fail 'legacy native classifier jar was not extracted' }

    Write-Host '==> launch real Java process through the full launch pipeline' -ForegroundColor Cyan
    $launchRaw = & $verdant instance launch $instance.id 2> (Join-Path $artifacts 'launch.err')
    if ($LASTEXITCODE -ne 0) { Fail "launch command exited $LASTEXITCODE" }
    $launch = ($launchRaw | Out-String | ConvertFrom-Json)
    if (-not $launch.exit.success -or $launch.exit.code -ne 0) {
        Get-Content (Join-Path $artifacts 'launch.err') -Tail 20 | Out-Host
        Fail "fixture game did not exit cleanly: code=$($launch.exit.code)"
    }
    $summary.launch = "exit 0 in $($launch.exit.elapsed_ms) ms"

    $logs = (& $verdant instance logs $instance.id --tail 20 | Out-String | ConvertFrom-Json).lines
    $logText = ($logs | ForEach-Object { $_.message }) -join "`n"
    foreach ($needle in 'Fixture Minecraft starting', 'user=Steve', 'Sound engine started', 'Stopping!') {
        if ($logText -notmatch [regex]::Escape($needle)) { Fail "log line missing: $needle" }
    }
    if ($logText -notmatch 'tokenPresent=true') { Fail 'access token was not passed to the game process' }
    $play = (& $verdant instance show $instance.id | Out-String | ConvertFrom-Json)
    if ($play.total_play_ms -le 0) { Fail 'playtime was not recorded' }
    $summary.playtime_ms = $play.total_play_ms

    Write-Host '==> skin library import' -ForegroundColor Cyan
    $skinPath = Join-Path $artifacts 'skin.png'
    python -c "from PIL import Image; Image.new('RGBA',(64,64),(27,217,106,255)).save(r'$skinPath')" 2>$null
    if (-not (Test-Path $skinPath)) { Fail 'could not create skin fixture PNG (python + pillow required for smoke)' }
    $skin = (& $verdant skin import --path $skinPath --name 'Emerald' --variant classic | Out-String | ConvertFrom-Json)
    if (-not $skin.id -or $skin.name -ne 'Emerald') { Fail 'skin import failed' }
    $summary.skin = "$($skin.name) ($($skin.variant))"

    Write-Host '==> clone + export + import' -ForegroundColor Cyan
    $clone = (& $verdant instance clone $instance.id | Out-String | ConvertFrom-Json)
    if (-not $clone.id -or $clone.id -eq $instance.id) { Fail 'clone failed' }
    $exportZip = Join-Path $artifacts 'export.zip'
    if (Test-Path $exportZip) { Remove-Item -Force $exportZip }
    & $verdant instance export $instance.id --out $exportZip | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $exportZip)) { Fail 'export failed' }
    $imported = (& $verdant instance import --zip $exportZip | Out-String | ConvertFrom-Json)
    if (-not $imported.id -or $imported.id -eq $instance.id) { Fail 'import failed' }
    $importedContent = @(& $verdant instance list-content $imported.id | Out-String | ConvertFrom-Json)
    if ($importedContent.Count -ne 1) { Fail "imported instance content count = $($importedContent.Count)" }
    $summary.clone_id = $clone.id
    $summary.imported_id = $imported.id

    Write-Host '==> bench (RSS + extract/hash throughput)' -ForegroundColor Cyan
    $bench = (& $verdant bench --rounds 2 --size-mb 8 | Out-String | ConvertFrom-Json)
    $summary.bench = [ordered]@{
        rss_before_mb = [math]::Round($bench.rss_before_mb, 2)
        rss_after_mb = [math]::Round($bench.rss_after_mb, 2)
        rss_growth_mb = [math]::Round($bench.rss_growth_mb, 2)
        throughput_mb_per_s = [math]::Round($bench.throughput_mb_per_s, 1)
    }

    $summaryPath = Join-Path $artifacts 'summary.json'
    ($summary | ConvertTo-Json -Depth 5) | Set-Content -Encoding UTF8 $summaryPath
    Write-Host ''
    Write-Host 'SMOKE PASSED' -ForegroundColor Green
    $summary | ConvertTo-Json -Depth 5
    if (-not $KeepArtifacts) { Remove-Item -Recurse -Force $homeDir -ErrorAction SilentlyContinue }
    exit 0
} finally {
    if ($fixtureProc -and -not $fixtureProc.HasExited) { Stop-Process -Id $fixtureProc.Id -Force -ErrorAction SilentlyContinue }
    Pop-Location
}
