# Prints nothing; returns the clickable positions (logical px) of the layout with this height.
# Built from crates/qd-ui/examples/positions.rs, so layout changes need no script changes.
param([double]$height)
# Same rule as crates/qd-win/src/location.rs: the weather page shows a hint row when location is off.
$consent = 'Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location'
$denied = @("HKLM:\$consent", "HKCU:\$consent", "HKCU:\$consent\NonPackaged") | Where-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).Value -eq 'Deny' }
$located = if ($denied) { '0' } else { '1' }
$repo = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'env.ps1') | Out-Null
Push-Location $repo
try { $lines = & cargo run -q -p qd-ui --example positions -- $height $located } finally { Pop-Location }
if ($LASTEXITCODE -ne 0) { throw 'positions example failed' }
$pos = @{}
foreach ($l in $lines) { $name, $x, $y = $l.Split(' '); $pos[$name] = @([int]$x, [int]$y) }
$pos