# Dot-source this to use the portable toolchain in the current shell only:
#   . .\scripts\env.ps1
$repo = Split-Path $PSScriptRoot -Parent
$tcDir = Join-Path $repo '.toolchain'
if (Test-Path (Join-Path $tcDir 'rust\bin\cargo.exe')) {
    $env:CARGO_HOME = Join-Path $tcDir 'cargo-home'
    $env:PATH = (@('rust\bin', 'llvm-mingw\bin', 'git\cmd') | ForEach-Object { Join-Path $tcDir $_ }) -join ';' | ForEach-Object { "$_;$env:PATH" }
}
# The real backend is not in the public repo: put its base URL in scripts\local-api-base.txt
# (git-ignored, one line) and every build from this shell uses it. Without it the app talks
# to the placeholder and gets no weather, holidays or updates.
$apiFile = Join-Path $PSScriptRoot 'local-api-base.txt'
if (-not $env:QINGDIAN_API_BASE -and (Test-Path $apiFile)) {
    $env:QINGDIAN_API_BASE = ([IO.File]::ReadAllText($apiFile)).Trim()
}
