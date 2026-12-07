# Usage: build.ps1           release build + size report
#        build.ps1 -Check    fmt + clippy + tests first
param([switch]$Check)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')
Set-Location (Split-Path $PSScriptRoot -Parent)

function Invoke-Cargo {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo $args failed" }
}

if ($Check) {
    Invoke-Cargo fmt --all --check
    Invoke-Cargo clippy --workspace --all-targets --locked '--' '-D' warnings
    Invoke-Cargo test --workspace --locked
}
Invoke-Cargo build --release --locked -p qingdian
$exe = Get-Item 'target\release\qingdian.exe'
'{0}: {1:N1} KB' -f $exe.FullName, ($exe.Length / 1KB)
