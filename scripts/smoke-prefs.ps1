# M5 checks on the real exe: first-run welcome, settings page, hotkey, autostart, update check
# against a local copy of the real backend route (tools\local-api). Never touches the user's
# settings, the real Run key, or the production server.
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$src = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'smoke.ps1'))
Add-Type ([regex]::Match($src, "(?s)@'\r?\n(.*?)\r?\n'@").Groups[1].Value)
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class K {
  [DllImport("user32")] public static extern bool RegisterHotKey(IntPtr h, int id, uint mods, uint vk);
  [DllImport("user32")] public static extern bool UnregisterHotKey(IntPtr h, int id);
  [DllImport("user32")] public static extern int GetDpiForSystem();
  [DllImport("user32")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@

$script:failed = 0
function Check($name, $ok, $note = '') {
    if (-not $ok) { $script:failed++ }
    '{0} {1} {2}' -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $note
}
function Wait-Until([scriptblock]$cond, [int]$ms = 3000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 20 }
    return $false
}

$data = Join-Path $env:TEMP "qd-prefs-$PID"
New-Item -ItemType Directory $data | Out-Null
$ini = Join-Path $data 'settings.ini'
$exe = Join-Path $data 'qdprefs.exe'
Copy-Item $(if ($env:QD_EXE) { $env:QD_EXE } else { Join-Path $repo 'target\release\qingdian.exe' }) $exe
$env:QINGDIAN_DATA = $data
Start-Process $exe -ArgumentList '--chime' -Wait   # first-launch antivirus scan
function Get-Ini($key) { if (Test-Path $ini) { ([IO.File]::ReadAllLines($ini) | Where-Object { $_ -like "$key = *" }) -replace '.* = ', '' } }
$scale = [K]::GetDpiForSystem() / 96.0
# Click in logical coordinates; the positions come from the layout code (see positions.ps1)
function Send-Click($x, $y) {
    $l = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale))
    [void][W]::PostMessage($script:pop, 0x201, [IntPtr]1, $l); [void][W]::PostMessage($script:pop, 0x202, [IntPtr]0, $l)
    Start-Sleep -Milliseconds 250
}
function Start-App {
    $script:p = Start-Process $exe -PassThru
    [void](Wait-Until { ($script:h = [W]::Window('QingDian.Calendar.Main', $script:p.Id)) -ne [IntPtr]::Zero })
    $script:pop = [W]::Window('QingDian.Calendar.Popup', $script:p.Id)
}
function Stop-App { [void][W]::PostMessage($script:h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); [void]$script:p.WaitForExit(3000) }
# The user may have the real app set to start with Windows: it must stay exactly as it is.
function Get-RealRun { "$((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).QingDianCalendar)" }
$realRun = Get-RealRun
$api = $null
try {
    # ---- first run: welcome page ----
    Start-App
    Check 'first run shows the welcome page' (Wait-Until { [W]::OnScreen($pop) } 4000)
    $r0 = New-Object W+RECT; [void][W]::GetWindowRect($pop, [ref]$r0)
    $pos = & (Join-Path $PSScriptRoot "positions.ps1") (($r0.B - $r0.T) / $scale)
    Check 'welcome is remembered at once' ((Get-Ini 'welcomed') -eq 'on')
    # "Start" button, then the calendar is shown in the same popup
    # Only the calendar reacts to the wheel; the welcome page does not.
    Add-Type -AssemblyName System.Drawing
    function Get-Pic { $r = New-Object W+RECT; [void][W]::GetWindowRect($pop, [ref]$r); $b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T - 120); $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($r.L, $r.T + 120, 0, 0, $b.Size); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Bmp); [BitConverter]::ToString([Security.Cryptography.SHA1]::Create().ComputeHash($m.ToArray())) }
    function Send-Wheel { [void][W]::PostMessage($pop, 0x20A, [IntPtr]([long]-120 -shl 16), [IntPtr]::Zero); Start-Sleep -Milliseconds 250 }
    $a = Get-Pic; Send-Wheel
    Check 'welcome page ignores the wheel' ((Get-Pic) -eq $a)
    Send-Click $pos.start[0] $pos.start[1]
    $a = Get-Pic; Send-Wheel
    Check 'start button leads to the calendar' ([W]::OnScreen($pop) -and (Get-Pic) -ne $a)
    [void][W]::PostKey($pop, 0x1B)
    Stop-App
    Start-App
    Start-Sleep -Milliseconds 1500
    Check 'welcome shows only once' (-not [W]::OnScreen($pop))

    # ---- settings page ----
    [IO.File]::WriteAllText($ini, "welcomed = on`r`nhotkey = Ctrl+Alt+Shift+F11`r`nchime_volume = 2`r`n")
    Stop-App; Start-App
    function Open-Settings { [void][W]::PostMessage($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x1007B); [void](Wait-Until { [W]::MenuOf($p.Id) }); foreach ($k in 0x26, 0x26, 0x0D) { [void][W]::PostKey($h, $k) }; [void](Wait-Until { [W]::OnScreen($pop) }) }
    Open-Settings
    Check 'menu opens the settings page' ([W]::OnScreen($pop))
    Send-Click $pos.chime[0] $pos.chime[1]        # chime toggle
    Check 'toggle writes the setting' ((Get-Ini 'chime') -eq 'off')
    Send-Click $pos.chime[0] $pos.chime[1]
    Check 'and back' ((Get-Ini 'chime') -eq 'on')
    Send-Click $pos.sunday[0] $pos.sunday[1]        # week starts on: Sunday
    Check 'week start choice' ((Get-Ini 'sunday_first') -eq 'on')
    Send-Click $pos.plain_icon[0] $pos.plain_icon[1]        # tray icon: digits only
    Check 'tray icon style' ((Get-Ini 'plain_icon') -eq 'on' -and -not $p.HasExited)
    $runKey = 'HKCU:\Software\QingDian\Test\Run'
    Send-Click $pos.autostart[0] $pos.autostart[1]         # start with Windows
    $cmd = (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).QingDianCalendar
    Check 'autostart writes the (test) Run key' ($cmd -eq "`"$exe`" --autostart") "$cmd"
    Check 'real Run key untouched' ((Get-RealRun) -eq $realRun)
    Send-Click $pos.replace_clock[0] $pos.replace_clock[1]        # replace the system clock (a test instance never really does)
    Check 'replace-clock toggle writes the setting' ((Get-Ini 'replace_clock') -eq 'off')
    Send-Click $pos.replace_clock[0] $pos.replace_clock[1]
    Check 'and back on' ((Get-Ini 'replace_clock') -eq 'on')
    Send-Click $pos.autostart[0] $pos.autostart[1]
    Check 'autostart off removes it' (-not (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).QingDianCalendar)
    # keyboard: Tab to the first control and press Space
    [void][W]::PostKey($pop, 0x09); [void][W]::PostKey($pop, 0x20); Start-Sleep -Milliseconds 250
    Check 'keyboard reaches controls' ($null -ne (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).QingDianCalendar)
    [void][W]::PostKey($pop, 0x20); Start-Sleep -Milliseconds 250
    [void][W]::PostKey($pop, 0x1B)
    Check 'Esc goes back to the calendar, popup stays' ([W]::OnScreen($pop))
    [void][W]::PostKey($pop, 0x1B)

    # ---- hotkey ----
    Check 'hotkey is really registered' (-not [K]::RegisterHotKey([IntPtr]::Zero, 7, 0x1 -bor 0x2 -bor 0x4, 0x7A))
    [void][W]::PostMessage($h, 0x312, [IntPtr]1, [IntPtr]::Zero)
    Check 'hotkey opens' (Wait-Until { [W]::OnScreen($pop) })
    [void][W]::PostMessage($h, 0x312, [IntPtr]1, [IntPtr]::Zero)
    Check 'hotkey closes' (Wait-Until { -not [W]::OnScreen($pop) })
    Stop-App
    Check 'hotkey released on exit' ([K]::RegisterHotKey([IntPtr]::Zero, 7, 0x1 -bor 0x2 -bor 0x4, 0x7A))
    # taken by someone else: the app still starts and says so
    Start-App
    Open-Settings
    Check 'app starts even if the hotkey is taken' ([W]::OnScreen($pop) -and -not $p.HasExited)
    [void][K]::UnregisterHotKey([IntPtr]::Zero, 7)
    [void][W]::PostKey($pop, 0x1B); [void][W]::PostKey($pop, 0x1B)
    Stop-App

    # ---- update check against the local backend ----
    $apiBase = if ($env:QINGDIAN_API_BASE) { $env:QINGDIAN_API_BASE } else { 'https://api.example.com' }
    $releaseUrl = "$apiBase/calendar/"
    $env:DESKTOP_RELEASE_FILE = Join-Path $data 'release.json'
    [IO.File]::WriteAllText($env:DESKTOP_RELEASE_FILE, ('{"latest":"9.9.9","url":"' + $releaseUrl + '","sha256":"","notes":""}'))
    $log = Join-Path $data 'api.log'
    $api = Start-Process node -ArgumentList '--no-warnings', (Join-Path $repo 'tools\local-api\server.mjs'), '39118' -PassThru -WindowStyle Hidden -RedirectStandardOutput $log
    [void](Wait-Until { (Test-Path $log) -and (Get-Content $log) -match 'listening' } 8000)
    $env:QINGDIAN_API = 'http://127.0.0.1:39118'
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $code = (Start-Process $exe -ArgumentList '--fetch', '2026' -Wait -PassThru).ExitCode
    Check 'fetch helper succeeds' ($code -eq 0) ('{0} ms' -f $sw.ElapsedMilliseconds)
    $cache = Join-Path $data 'cache'
    Check 'holidays cached for this and next year' ((Test-Path "$cache\holidays-2026.json") -and (Test-Path "$cache\holidays-2027.json"))
    $out = Join-Path $data 'open.txt'
    Start-Process $exe -ArgumentList '--open', 'update' -Wait -RedirectStandardOutput $out
    Check 'download link comes from the checked cache' ((Get-Content $out) -eq $releaseUrl)
    [void](Start-Process $exe -ArgumentList '--fetch', '2026' -Wait -PassThru)
    $lines = Get-Content $log
    Check 'second fetch gets 304' (@($lines | Where-Object { $_ -match ' 304 ' }).Count -eq 3) "$(@($lines | Where-Object { $_ -match ' 304 ' }).Count) of 3"
    Check 'user agent has no personal data' (@($lines | Where-Object { $_ -match 'ua=' -and $_ -notmatch 'ua=QingDianCalendar/[\d.]+$' }).Count -eq 0)
    # the app reads it: menu now offers the download
    Start-App
    Open-Settings
    Send-Click $pos.update[0] $pos.update[1]        # check-for-update / download button
    $q = Get-Process -Id $p.Id
    Check 'main process loaded no network DLL' (-not ($q.Modules | Where-Object { $_.ModuleName -match 'winhttp' }))
    [void][W]::PostKey($pop, 0x1B); [void][W]::PostKey($pop, 0x1B)
    Stop-App
    # ---- weather ----
    Add-Type -AssemblyName System.Drawing
    # the weather area, without the ticking clock
    function Get-Pic0 { $r = New-Object W+RECT; [void][W]::GetWindowRect($pop, [ref]$r); $b = New-Object Drawing.Bitmap ([int]($pos.weather_size[0] * $scale)), ([int]($pos.weather_size[1] * $scale)); $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($r.L + [int]($pos.weather_from[0] * $scale), $r.T + [int]($pos.weather_from[1] * $scale), 0, 0, $b.Size); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Bmp); [BitConverter]::ToString([Security.Cryptography.SHA1]::Create().ComputeHash($m.ToArray())) }
    $wx = Join-Path $cache "weather.txt"
    function Get-Wx { @(Get-Content $log | Where-Object { $_ -match "/api/weather" }) }
    function Open-Calendar { [void][W]::PostMessage($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x10201); [void][W]::PostMessage($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x10400); [void](Wait-Until { [W]::OnScreen($pop) }) }
    # With weather shown, clicking it opens the forecast window (scripts\smoke-forecast.ps1
    # tests that window in detail); the city is chosen there, under "switch city".
    function Click-Fc($x, $y) { $l = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale)); [void][W]::PostMessage($script:fc, 0x201, [IntPtr]1, $l); [void][W]::PostMessage($script:fc, 0x202, [IntPtr]0, $l); Start-Sleep -Milliseconds 250 }
    function Switch-City {
        $r = New-Object W+RECT; [void][W]::GetWindowRect($script:fc, [ref]$r)
        $y = [int]($r.T + 36 * $scale)
        $x = (40..400 | Where-Object { [K]::SendMessage($script:fc, 0x84, [IntPtr]::Zero, [IntPtr](($y -shl 16) -bor [int]($r.L + $_ * $scale))).ToInt64() -eq 1 } | Select-Object -First 1)
        if ($x) { Click-Fc ($x + 10) 36 }
        [bool]$x
    }
    Remove-Item $wx -ErrorAction SilentlyContinue
    [IO.File]::WriteAllText($ini, "welcomed = on`r`nhotkey = off`r`nchime = off`r`nweather_city = auto`r`n")
    $n0 = (Get-Wx).Count
    Start-App; Start-Sleep -Milliseconds 1500
    Check "no weather request before the calendar is opened" ((Get-Wx).Count -eq $n0)
    Open-Calendar
    Check "opening the calendar fetches the weather" (Wait-Until { Test-Path $wx } 8000)
    Check "automatic location sends no coordinates" (@(Get-Wx)[-1] -match "GET /api/weather 200") "$(@(Get-Wx)[-1])"
    Start-Sleep -Milliseconds 400
    $a = Get-Pic0
    [void][W]::PostKey($pop, 0x1B); Start-Sleep -Milliseconds 400
    $n1 = (Get-Wx).Count
    Open-Calendar; Start-Sleep -Milliseconds 1500
    Check "reopening soon does not fetch again" ((Get-Wx).Count -eq $n1)
    Check "same weather from the cache" ((Get-Pic0) -eq $a)
    Send-Click $pos.weather[0] $pos.weather[1]
    Check "clicking the weather opens the forecast window" (Wait-Until { ($script:fc = [W]::Window('QingDian.Calendar.Forecast', $p.Id)) -ne [IntPtr]::Zero })
    Start-Sleep -Milliseconds 200
    # forecast -> switch city -> province -> city
    Check "switch city found in the forecast window" (Switch-City)
    Click-Fc $pos.fc_province[0] $pos.fc_province[1]
    Click-Fc $pos.fc_city[0] $pos.fc_city[1]
    Check "city is chosen and saved" (Wait-Until { (Get-Ini "weather_city") -match "/" }) "$(Get-Ini 'weather_city')"
    Check "its weather is fetched by coordinates" (Wait-Until { @(Get-Wx)[-1] -match "lat=32\.06&lng=118\.78 200" } 8000) "$(@(Get-Wx)[-1])"
    Check "cache belongs to that city" (Wait-Until { (Get-Content $wx)[1] -eq "3206,11878" })
    $q = Get-Process -Id $p.Id
    Check "main process still has no network DLL" (-not ($q.Modules | Where-Object { $_.ModuleName -match "winhttp" })) ("private={0:N2} MB" -f ($q.PrivateMemorySize64 / 1MB))
    [void][W]::PostKey($fc, 0x1B)
    Check "Esc closes the forecast window" (Wait-Until { [W]::Window('QingDian.Calendar.Forecast', $p.Id) -eq [IntPtr]::Zero })
    # off, with the on/off switch on the settings page: nothing is requested any more
    Open-Calendar
    Send-Click $pos.settings[0] $pos.settings[1]
    Send-Click $pos.weather_toggle[0] $pos.weather_toggle[1]
    Check "weather can be turned off in settings" ((Get-Ini "weather") -eq "off")
    [void][W]::PostKey($pop, 0x1B); [void][W]::PostKey($pop, 0x1B); Start-Sleep -Milliseconds 300
    Stop-App
    $n2 = (Get-Wx).Count
    Start-App; Open-Calendar; Start-Sleep -Milliseconds 1500
    Check "off: no requests" ((Get-Wx).Count -eq $n2)
    Check "weather was really drawn in the header" ((Get-Pic0) -ne $a)
    Stop-App
    # answers that must not be shown: empty text with 0 degrees (Hong Kong), broken JSON, error, redirect, huge
    $keep = [IO.File]::ReadAllText($wx)
    foreach ($bad in @("2228,11417", "100,100"), @("3000,10000", "broken JSON"), @("3100,10000", "error 502"), @("3200,10000", "redirect"), @("3300,10000", "3 MB body")) {
        $code = (Start-Process $exe -ArgumentList "--weather", $bad[0] -Wait -PassThru).ExitCode
        Check "rejected: $($bad[0])" ($code -eq 1 -and [IO.File]::ReadAllText($wx) -eq $keep) "exit $code"
    }
    foreach ($arg in "x", "1", "9001,0", "1,2,3") { Check "bad argument $arg" ((Start-Process $exe -ArgumentList "--weather", $arg -Wait -PassThru).ExitCode -eq 2) }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $code = (Start-Process $exe -ArgumentList "--weather", "3400,10000" -Wait -PassThru).ExitCode
    Check "silent server is given up on" ($code -eq 1 -and $sw.ElapsedMilliseconds -lt 26000) ("{0:N1} s" -f $sw.Elapsed.TotalSeconds)
    # server down: nothing breaks, old cache stays
    Stop-Process -Id $api.Id; $api = $null
    $code = (Start-Process $exe -ArgumentList '--fetch', '2026' -Wait -PassThru).ExitCode
    Check 'fetch fails cleanly when offline' ($code -eq 1 -and (Test-Path "$cache\holidays-2027.json"))
    $code = (Start-Process $exe -ArgumentList '--fetch', 'x' -Wait -PassThru).ExitCode
    Check 'bad fetch argument' ($code -eq 2)
}
finally {
    if ($script:p -and -not $script:p.HasExited) { $script:p.Kill() }
    if ($api) { Stop-Process -Id $api.Id -ErrorAction SilentlyContinue }
    Get-Process qdprefs -ErrorAction SilentlyContinue | Stop-Process -Force -Confirm:$false
    Remove-Item -Recurse -Force 'HKCU:\Software\QingDian\Test' -ErrorAction SilentlyContinue
    if ((Test-Path 'HKCU:\Software\QingDian') -and -not (Get-ChildItem 'HKCU:\Software\QingDian') -and -not (Get-Item 'HKCU:\Software\QingDian').Property) { Remove-Item 'HKCU:\Software\QingDian' }
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $data
}
"failed: $script:failed"
exit $script:failed
