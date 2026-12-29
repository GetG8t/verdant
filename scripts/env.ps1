# Dot-source this file from other scripts. It makes cargo available and works
# around paths containing ';' (which break node_modules/.bin and some mingw tools).
$ErrorActionPreference = 'Stop'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (Test-Path $cargoBin) { $env:Path = "$cargoBin;$env:Path" }
}

# On this machine Tauri is built with the GNU toolchain; make MinGW tools visible.
$winlibs = Join-Path $env:USERPROFILE 'tools\winlibs\mingw64\bin'
if ((Test-Path $winlibs) -and ($env:Path -notlike "*$winlibs*")) {
    $env:Path = "$winlibs;$env:Path"
}

$script:RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

if ($script:RepoRoot -match ';') {
    $drive = $null
    foreach ($letter in 'V','W','X','Y','Z','U','T','S','R','Q','P','O','N','M') {
        if (-not (Test-Path "${letter}:\")) { $drive = "${letter}:"; break }
    }
    if (-not $drive) { throw 'No free drive letter for subst; rename the project path to avoid semicolons.' }
    & subst $drive /D 2>$null | Out-Null
    & subst $drive $script:RepoRoot | Out-Null
    $script:RepoRoot = "$drive\"
}

# mingw dlltool/windres fails when TMP contains ';'.
if ($env:TEMP -match ';' -or $env:TMP -match ';') {
    $clean = Join-Path $env:LOCALAPPDATA 'Temp\verdant-build'
    New-Item -ItemType Directory -Force -Path $clean | Out-Null
    $env:TEMP = $clean
    $env:TMP = $clean
}

if (-not $env:CARGO_TARGET_DIR) {
    $script:DefaultTarget = Join-Path $script:RepoRoot 'target'
}
