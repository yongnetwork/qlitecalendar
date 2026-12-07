# Dot-source this to use the portable toolchain in the current shell only:
#   . .\scripts\env.ps1
$repo = Split-Path $PSScriptRoot -Parent
$tcDir = Join-Path $repo '.toolchain'
if (Test-Path (Join-Path $tcDir 'rust\bin\cargo.exe')) {
    $env:CARGO_HOME = Join-Path $tcDir 'cargo-home'
    $env:PATH = (@('rust\bin', 'llvm-mingw\bin', 'git\cmd') | ForEach-Object { Join-Path $tcDir $_ }) -join ';' | ForEach-Object { "$_;$env:PATH" }
}
