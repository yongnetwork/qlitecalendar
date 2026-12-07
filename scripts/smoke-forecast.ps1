# Forecast window on the real exe: isolated instance, weather from a prepared cache (no network).
# Opens it from the calendar, checks drag/close/Esc, and the weather settings shown inside it
# ("switch city": province -> city, auto, weather off). Never touches the user's settings.
# -ShotDir saves PrintWindow pictures of the forecast and its settings page there.
param([string]$ShotDir)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$src = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'smoke.ps1'))
Add-Type ([regex]::Match($src, "(?s)@'\r?\n(.*?)\r?\n'@").Groups[1].Value)
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class F {
  [DllImport("user32")] public static extern int GetDpiForSystem();
  [DllImport("user32")] public static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
}
'@
[void][W]::SetProcessDPIAware()
$failed = 0
function Check($name, $ok, $note = '') { if (-not $ok) { $script:failed++ }; '{0} {1} {2}' -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $note }
function Wait-Until([scriptblock]$c, [int]$ms = 3000) { $s = [Diagnostics.Stopwatch]::StartNew(); while ($s.ElapsedMilliseconds -lt $ms) { if (& $c) { return $true }; Start-Sleep -Milliseconds 20 }; $false }
$scale = [F]::GetDpiForSystem() / 96.0

$data = Join-Path $env:TEMP "qd-fc-$PID"
New-Item -ItemType Directory $data | Out-Null
New-Item -ItemType Directory (Join-Path $data 'cache') | Out-Null
$ini = Join-Path $data 'settings.ini'
$exe = Join-Path $data 'qdfc.exe'
Copy-Item $(if ($env:QD_EXE) { $env:QD_EXE } else { Join-Path $repo 'target\release\qingdian.exe' }) $exe
[IO.File]::WriteAllText($ini, "welcomed = on`r`nhotkey = off`r`nchime = off`r`nreplace_clock = off`r`n")
function Get-Ini($key) { if (Test-Path $ini) { ([IO.File]::ReadAllLines($ini) | Where-Object { $_ -like "$key = *" }) -replace '.* = ', '' } }
# Chinese texts as JSON escapes so this file stays ASCII
$t0 = [DateTime]::Today
function D($i) { $t0.AddDays($i).ToString('yyyy-MM-dd') }
$days = @(
  "{`"date`":`"$(D 0)`",`"dayWeather`":`"~u6674`",`"nightWeather`":`"~u6674`",`"high`":12,`"low`":1,`"wind`":`"~u5317~u98ce 1-3~u7ea7`"}",
  "{`"date`":`"$(D 1)`",`"dayWeather`":`"~u5c0f~u96e8`",`"nightWeather`":`"~u4e2d~u96e8`",`"high`":9,`"low`":3,`"wind`":`"~u4e1c~u5317~u98ce 3-4~u7ea7`"}",
  "{`"date`":`"$(D 2)`",`"dayWeather`":`"~u591a~u4e91`",`"nightWeather`":`"~u9634`",`"high`":-2,`"low`":-9,`"wind`":`"~u5317~u98ce 4-5~u7ea7`"}",
  "{`"date`":`"$(D 3)`",`"dayWeather`":`"~u96e8~u5939~u96ea`",`"nightWeather`":`"~u6674`",`"high`":0,`"low`":-7,`"wind`":`"~u5357~u98ce 1-3~u7ea7`"}"
) -join ','
$json = "{`"city`":`"~u6e58~u6f6d~u5e02`",`"district`":`"~u5cb3~u5858~u533a`",`"weather`":`"~u6674~u8f6c~u591a~u4e91`",`"temp`":8,`"low`":1,`"high`":12,`"humidity`":65,`"wind`":`"~u5357~u98ce 2~u7ea7`",`"reportTime`":`"$(D 0) 14:50:00`",`"source`":`"gps`",`"days`":[$days]}"
# ~uXXXX stands for the JSON escape (backslash u XXXX)
$json = $json.Replace('~u', [string][char]92 + 'u')
# the app's clock is FILETIME milliseconds (since 1601)
$now = [long]([DateTime]::UtcNow.ToFileTimeUtc() / 10000)
[IO.File]::WriteAllText((Join-Path $data 'cache\weather.txt'), "$now`nauto`n$json")
$env:QINGDIAN_DATA = $data; Remove-Item Env:QINGDIAN_API -ErrorAction SilentlyContinue; Remove-Item Env:QINGDIAN_CLOCK -ErrorAction SilentlyContinue
Start-Process $exe -ArgumentList '--chime' -Wait   # first-launch antivirus scan
$p = Start-Process $exe -PassThru
function Get-Fc { [W]::Window('QingDian.Calendar.Forecast', $p.Id) }
function Post-Click($hwnd, $x, $y) { $l = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale)); [void][W]::PostMessage($hwnd, 0x201, [IntPtr]1, $l); [void][W]::PostMessage($hwnd, 0x202, [IntPtr]0, $l); Start-Sleep -Milliseconds 250 }
function Save-Shot($hwnd, $name) {
    if (-not $ShotDir) { return }
    $r = New-Object W+RECT; [void][W]::GetWindowRect($hwnd, [ref]$r)
    $b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b)
    $dc = $g.GetHdc(); [void][F]::PrintWindow($hwnd, $dc, 2); $g.ReleaseHdc($dc); $b.Save((Join-Path $ShotDir $name))
}
# WM_NCHITTEST at a logical point: 2 = caption (drag), 1 = client (button)
function Hit($hwnd, $x, $y) { $r = New-Object W+RECT; [void][W]::GetWindowRect($hwnd, [ref]$r); [F]::SendMessage($hwnd, 0x84, [IntPtr]::Zero, [IntPtr]((([int]($r.T + $y * $scale)) -shl 16) -bor [int]($r.L + $x * $scale))).ToInt64() }
try {
    [void](Wait-Until { ($script:h = [W]::Window('QingDian.Calendar.Main', $p.Id)) -ne [IntPtr]::Zero })
    $pop = [W]::Window('QingDian.Calendar.Popup', $p.Id)
    function Open-Forecast {
        [W]::Click($h); [void](Wait-Until { [W]::OnScreen($pop) })
        Post-Click $pop $pos.weather[0] $pos.weather[1]
        $ok = Wait-Until { ($script:fc = Get-Fc) -ne [IntPtr]::Zero -and [W]::IsWindowVisible($script:fc) }
        Start-Sleep -Milliseconds 200
        $ok
    }
    # the "switch city" button follows the city name: find it along the title row
    function Switch-City {
        $x = (40..400 | Where-Object { (Hit $fc $_ 36) -eq 1 } | Select-Object -First 1)
        if ($x) { Post-Click $fc ($x + 10) 36 }
        [bool]$x
    }
    [W]::Click($h)
    Check 'calendar opens' (Wait-Until { [W]::OnScreen($pop) })
    $r0 = New-Object W+RECT; [void][W]::GetWindowRect($pop, [ref]$r0)
    $pos = & (Join-Path $PSScriptRoot 'positions.ps1') (($r0.B - $r0.T) / $scale)
    Check 'no forecast window yet' ((Get-Fc) -eq [IntPtr]::Zero)
    Post-Click $pop $pos.weather[0] $pos.weather[1]
    Check 'clicking the weather opens the forecast' (Wait-Until { ($script:fc = Get-Fc) -ne [IntPtr]::Zero -and [W]::IsWindowVisible($script:fc) })
    Check 'calendar popup closes' (Wait-Until { -not [W]::OnScreen($pop) })
    $r = New-Object W+RECT; [void][W]::GetWindowRect($fc, [ref]$r)
    Check 'size follows DPI' ([math]::Abs(($r.R - $r.L) - 800 * $scale) -le 1 -and [math]::Abs(($r.B - $r.T) - 400 * $scale) -le 1) ("{0}x{1}" -f ($r.R - $r.L), ($r.B - $r.T))
    $ex = [F]::GetWindowLong($fc, -20)
    Check 'tool window, not topmost' (($ex -band 0x80) -ne 0 -and ($ex -band 0x8) -eq 0) ('0x{0:X}' -f $ex)
    Start-Sleep -Milliseconds 300
    Save-Shot $fc 'forecast.png'
    Check 'empty area drags the window' ((Hit $fc 300 300) -eq 2)
    Check 'close button is a button' ((Hit $fc $pos.fc_close[0] $pos.fc_close[1]) -eq 1)
    [void][W]::PostKey($fc, 0x1B)
    Check 'Esc closes it' (Wait-Until { (Get-Fc) -eq [IntPtr]::Zero })
    [void](Open-Forecast)
    Post-Click $fc $pos.fc_close[0] $pos.fc_close[1]
    Check 'X closes it' (Wait-Until { (Get-Fc) -eq [IntPtr]::Zero })

    # ---- weather settings inside the window ----
    [void](Open-Forecast)
    Check 'switch city button found' (Switch-City)
    Check 'switch city keeps the window open' ((Get-Fc) -eq $fc -and [W]::IsWindowVisible($fc))
    Check 'and does not open the calendar' (-not [W]::OnScreen($pop))
    Check 'settings page has a back button' ((Hit $fc $pos.fc_back[0] $pos.fc_back[1]) -eq 1)
    Save-Shot $fc 'forecast-settings.png'
    [void][W]::PostKey($fc, 0x1B); Start-Sleep -Milliseconds 200
    Check 'Esc on the settings page goes back, window stays' ((Get-Fc) -eq $fc)
    [void][W]::PostKey($fc, 0x1B)
    Check 'second Esc closes it' (Wait-Until { (Get-Fc) -eq [IntPtr]::Zero })
    # back button
    [void](Open-Forecast); [void](Switch-City)
    Post-Click $fc $pos.fc_back[0] $pos.fc_back[1]
    Check 'back button returns to the forecast' ((Hit $fc $pos.fc_back[0] $pos.fc_back[1]) -eq 2)
    # province -> city: saved, window back on the forecast
    [void](Switch-City)
    Post-Click $fc $pos.fc_province[0] $pos.fc_province[1]
    Save-Shot $fc 'forecast-cities.png'
    Post-Click $fc $pos.fc_city[0] $pos.fc_city[1]
    Check 'city chosen in the window is saved' (Wait-Until { (Get-Ini 'weather_city') -match '/' }) "$(Get-Ini 'weather_city')"
    Check 'window stays open on the forecast' ((Get-Fc) -eq $fc -and (Hit $fc $pos.fc_back[0] $pos.fc_back[1]) -eq 2)
    # auto again
    [void](Switch-City)
    Post-Click $fc $pos.fc_auto_chosen[0] $pos.fc_auto_chosen[1]
    Check 'auto is saved' (Wait-Until { (Get-Ini 'weather_city') -notmatch '/' }) "$(Get-Ini 'weather_city')"
    # weather off from the window: stays on the settings page
    [void](Switch-City)
    Post-Click $fc $pos.fc_weather_toggle[0] $pos.fc_weather_toggle[1]
    Check 'weather can be turned off in the window' (Wait-Until { (Get-Ini 'weather') -eq 'off' })
    Check 'still on the settings page' ((Hit $fc $pos.fc_back[0] $pos.fc_back[1]) -eq 1)
    Post-Click $fc $pos.fc_weather_toggle[0] $pos.fc_weather_toggle[1]
    Check 'and on again' (Wait-Until { (Get-Ini 'weather') -eq 'on' })
    [void][W]::PostKey($fc, 0x1B); [void][W]::PostKey($fc, 0x1B)
    Check 'closed' (Wait-Until { (Get-Fc) -eq [IntPtr]::Zero })
    $q = Get-Process -Id $p.Id
    'main process private {0:N2} MB, GDI {1}' -f ($q.PrivateMemorySize64 / 1MB), [W]::GetGuiResources($q.Handle, 0)
}
finally {
    [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(3000)) { $p.Kill() }
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $data
}
"failed: $failed"
