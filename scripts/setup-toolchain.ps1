# Portable toolchain installer. Everything goes into <repo>\.toolchain.
# No admin, no registry, no PATH change. Delete .toolchain to uninstall.
# Keep this file ASCII: Windows PowerShell 5.1 misreads UTF-8 without BOM.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$tc = Join-Path $root '.toolchain'
$dl = Join-Path $tc 'downloads'
New-Item -ItemType Directory -Force $dl | Out-Null

$rustVer = '1.100.1'
$rustBase = 'https://static.rust-lang.org/dist/2026-11-27'
$triple = 'x86_64-pc-windows-gnullvm'

# Name, Url, Sha256. Hashes: Rust release manifest (2026-11-27) and GitHub release digests.
$packages = @(
    @{ Name = 'rustc';      Url = "$rustBase/rustc-$rustVer-$triple.tar.gz";    Sha = '8571292d5198c1b8186d38d1d0ddd5c0f3d6b0489e6611436b6bd59f450588b3' }
    @{ Name = 'cargo';      Url = "$rustBase/cargo-$rustVer-$triple.tar.gz";    Sha = '18002b0f4d3a9a5b9f9284502fe14bac261c3409869b7f2d479d767013f1eba3' }
    @{ Name = 'rust-std';   Url = "$rustBase/rust-std-$rustVer-$triple.tar.gz"; Sha = '3858309a06a1b15fadc5b976e58dff6a121242c97553596a5986329a1fb4395c' }
    @{ Name = 'clippy';     Url = "$rustBase/clippy-$rustVer-$triple.tar.gz";   Sha = '616ae45ccfbf5c02651041317797f35d1ae0507e92bbffb466101f1d010a4777' }
    @{ Name = 'rustfmt';    Url = "$rustBase/rustfmt-$rustVer-$triple.tar.gz";  Sha = '0174fea3e875e87568ae962736edb56ad69010e851d18679fa28cc5030edd654' }
    @{ Name = 'llvm-mingw'; Url = 'https://github.com/mstorsjo/llvm-mingw/releases/download/20261117/llvm-mingw-20261117-ucrt-x86_64.zip'; Sha = '4d002e330a0f703625aa5ccbc37e96f8f824413e163bfc7336774aabd2c3a412' }
    @{ Name = 'git';        Url = 'https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.1/MinGit-2.56.1-64-bit.zip'; Sha = '4a92850b6e917da4fd010669b614b55dccf5b0ec333a534cc4be4700dfefdafd' }
)

foreach ($p in $packages) {
    $stamp = Join-Path $tc "$($p.Name).ok"
    if ((Test-Path $stamp) -and ((Get-Content $stamp) -eq $p.Sha)) { "$($p.Name): ok"; continue }

    $file = Join-Path $dl (Split-Path $p.Url -Leaf)
    "$($p.Name): downloading"
    # Resume after dropped connections: curl --retry does not cover error 56.
    $got = ''
    for ($try = 1; $try -le 20; $try++) {
        if (Test-Path $file) {
            $got = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
            if ($got -eq $p.Sha) { break }
        }
        & curl.exe -sSfL --connect-timeout 30 --speed-limit 1024 --speed-time 60 -C - -o $file $p.Url
        if ($LASTEXITCODE -eq 0) {
            # Complete file: a wrong hash here cannot be fixed by resuming.
            $got = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
            if ($got -ne $p.Sha) { Remove-Item $file -Force }
            break
        }
        "  retry $try (curl $LASTEXITCODE)"
        Start-Sleep -Seconds 3
    }
    if ($got -ne $p.Sha) { throw "download failed or SHA256 mismatch: $($p.Name) $got" }

    # Each archive is unpacked into its own empty directory.
    $tmp = Join-Path $tc "unpack-$($p.Name)"
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
    New-Item -ItemType Directory $tmp | Out-Null
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $tmp
    if ($LASTEXITCODE -ne 0) { throw "unpack failed: $($p.Name)" }

    switch ($p.Name) {
        'llvm-mingw' {
            $inner = Get-ChildItem $tmp -Directory | Select-Object -First 1
            $dest = Join-Path $tc 'llvm-mingw'
            if (Test-Path $dest) { Remove-Item $dest -Recurse -Force }
            Move-Item $inner.FullName $dest
            # 32-bit targets are never built here; drop them to save disk space.
            foreach ($d in 'i686-w64-mingw32', 'armv7-w64-mingw32') {
                $x = Join-Path $dest $d
                if (Test-Path $x) { Remove-Item $x -Recurse -Force }
            }
        }
        'git' {
            $dest = Join-Path $tc 'git'
            if (Test-Path $dest) { Remove-Item $dest -Recurse -Force }
            Move-Item $tmp $dest
        }
        default {
            # Rust tarball layout: <pkg-dir>/<component>/{bin,lib,...}, merged into one sysroot.
            $inner = Get-ChildItem $tmp -Directory | Select-Object -First 1
            foreach ($comp in Get-ChildItem $inner.FullName -Directory) {
                & robocopy.exe $comp.FullName (Join-Path $tc 'rust') /E /MOVE /NFL /NDL /NJH /NJS /NP /XF manifest.in /XD doc | Out-Null
                if ($LASTEXITCODE -ge 8) { throw "copy failed: $($p.Name)" }
            }
        }
    }
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
    Remove-Item $file -Force
    Set-Content -Path $stamp -Value $p.Sha -Encoding ascii
    "$($p.Name): installed"
}
'toolchain ready'
exit 0
