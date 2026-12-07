# Usage: package.ps1 [-Version 0.1.0] [-TargetDir target\pkg] [-SkipBuild]
param(
    [string]$Version = '',
    [string]$TargetDir = '',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

if (-not $Version) {
    $toml = Get-Content (Join-Path $root 'Cargo.toml') -Raw
    if ($toml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw 'Cannot determine version from Cargo.toml'
    }
}
$Version = $Version.TrimStart('v')

$cargoTarget = if ($TargetDir) { $TargetDir } else { 'target' }
$exePath = Join-Path $root (Join-Path $cargoTarget 'release\qingdian.exe')

if (-not $SkipBuild) {
    . (Join-Path $PSScriptRoot 'env.ps1')
    $buildArgs = @('build', '--release', '--locked', '-p', 'qingdian')
    if ($TargetDir) {
        $buildArgs += @('--target-dir', $TargetDir)
    }
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
}

if (-not (Test-Path $exePath)) {
    throw "Executable not found: $exePath"
}

$dist = Join-Path $root 'dist'
$portableDir = Join-Path $dist 'portable'
if (Test-Path $portableDir) {
    Remove-Item $portableDir -Recurse -Force
}
New-Item -ItemType Directory -Path $portableDir -Force | Out-Null
Copy-Item $exePath (Join-Path $portableDir 'qingdian.exe') -Force

$zipName = "qlitecalendar-v$Version-win-x64.zip"
$zipPath = Join-Path $dist $zipName
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path (Join-Path $portableDir '*') -DestinationPath $zipPath -CompressionLevel Optimal
Remove-Item $portableDir -Recurse -Force

$iscc = $null
$cmd = Get-Command iscc -ErrorAction SilentlyContinue
if ($cmd) {
    $iscc = $cmd.Source
} else {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe'
    )
    $iscc = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) {
    throw 'Inno Setup (ISCC.exe) not found. Install JRSoftware.InnoSetup first.'
}

$issPath = Join-Path $root 'installer\qlitecalendar.iss'
& $iscc "/DMyAppVersion=$Version" "/DExePath=$exePath" "/O$dist" $issPath
if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }

$setupName = "qlitecalendar-v$Version-win-x64-setup.exe"
$setupPath = Join-Path $dist $setupName
if (-not (Test-Path $setupPath)) {
    throw "Setup executable not generated: $setupPath"
}

$sumPath = Join-Path $dist 'SHA256SUMS.txt'
$sumLines = @($setupPath, $zipPath) | ForEach-Object {
    $h = (Get-FileHash $_ -Algorithm SHA256).Hash.ToLowerInvariant()
    "$h  $(Split-Path $_ -Leaf)"
}
[IO.File]::WriteAllLines($sumPath, $sumLines)

Get-Item $setupPath, $zipPath, $sumPath | Select-Object Name, Length
