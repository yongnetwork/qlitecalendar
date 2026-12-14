# Taskbar clock replacement on the real taskbar (Windows 10). Own settings directory and mutex.
# Covers the system clock for about a minute; it must look exactly as before afterwards.
#   -Shot <prefix>  saves before/attached/hover/after pictures of the tray area
param([string]$Shot)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$src = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'smoke.ps1'))
Add-Type ([regex]::Match($src, "(?s)@'\r?\n(.*?)\r?\n'@").Groups[1].Value)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class B {
  [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32")] public static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32")] public static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
  [DllImport("user32")] public static extern IntPtr WindowFromPoint(long p);
  [DllImport("user32")] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint ms, out IntPtr r);
  public static IntPtr Bar() { return FindWindow("Shell_TrayWnd", null); }
  public static IntPtr Tray() { return FindWindowEx(Bar(), IntPtr.Zero, "TrayNotifyWnd", null); }
  public static IntPtr SysClock() { return FindWindowEx(Tray(), IntPtr.Zero, "TrayClockWClass", null); }
  public static IntPtr Ours() { return FindWindowEx(SysClock(), IntPtr.Zero, "QingDian.Calendar.Clock", null); }
  [DllImport("user32")] static extern int GetWindowLong(IntPtr h, int i);
  public static bool Clips() { return (GetWindowLong(SysClock(), -16) & 0x02000000) != 0; }
  [DllImport("user32")] static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr g, uint f);
  public static bool Redraw(IntPtr h) { return RedrawWindow(h, IntPtr.Zero, IntPtr.Zero, 0x105); }
  public static double PingMs() { var s = System.Diagnostics.Stopwatch.StartNew(); IntPtr r; return SendMessageTimeout(Bar(), 0, IntPtr.Zero, IntPtr.Zero, 2, 5000, out r) == IntPtr.Zero ? -1 : s.Elapsed.TotalMilliseconds; }
}
'@
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
[void][W]::SetProcessDPIAware()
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
function Get-Rect($h) { $r = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$r); $r }
function Get-Text($r) { "$($r.L),$($r.T),$($r.R),$($r.B)" }
$cr = Get-Rect ([B]::SysClock())
function Get-Bitmap($l, $t, $w, $h) { $b = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($l, $t, 0, 0, $b.Size); $g.Dispose(); $b }
function Get-Pic { $b = Get-Bitmap $cr.L $cr.T ($cr.R - $cr.L) ($cr.B - $cr.T); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Bmp); $b.Dispose(); , $m.ToArray() }
# Number of pixels that differ clearly (acrylic noise changes by a few levels on its own)
function Get-Diff($a, $b) { $n = 0; for ($i = 54; $i -lt $a.Length; $i += 4) { if ([math]::Abs([int]$a[$i] - $b[$i]) -gt 40 -or [math]::Abs([int]$a[$i + 1] - $b[$i + 1]) -gt 40) { $n++ } }; $n }
function Save-Shot($name) { if ($Shot) { $b = Get-Bitmap ($cr.L - 150) $cr.T 260 ($cr.B - $cr.T); $b.Save("$Shot-$name.png"); $b.Dispose() } }
# Avoid a minute change in the middle of a before/after comparison
function Wait-QuietMinute($need) { while ((Get-Date).Second -gt 59 - $need) { Start-Sleep -Milliseconds 300 } }

$data = Join-Path $env:TEMP "qd-clock-$PID"
New-Item -ItemType Directory $data | Out-Null
$ini = Join-Path $data 'settings.ini'
[IO.File]::WriteAllText($ini, "welcomed = on`r`nhotkey = off`r`nchime = off`r`nreplace_clock = on`r`n")
$exe = Join-Path $data 'qdclock.exe'
Copy-Item $(if ($env:QD_EXE) { $env:QD_EXE } else { Join-Path $repo 'target\release\qingdian.exe' }) $exe
$env:QINGDIAN_DATA = $data; $env:QINGDIAN_CLOCK = '1'
Start-Process $exe -ArgumentList '--chime' -Wait
function Start-App {
    $script:p = Start-Process $exe -PassThru
    [void](Wait-Until { ($script:h = [W]::Window('QingDian.Calendar.Main', $script:p.Id)) -ne [IntPtr]::Zero })
    $script:pop = [W]::Window('QingDian.Calendar.Popup', $script:p.Id)
}
function Send-Click { $o = [B]::Ours(); [void][W]::PostMessage($o, 0x201, [IntPtr]1, [IntPtr]0x140014); [void][W]::PostMessage($o, 0x202, [IntPtr]0, [IntPtr]0x140014) }
try {
    Check 'system clock found' ([B]::SysClock() -ne [IntPtr]::Zero -and [B]::Ours() -eq [IntPtr]::Zero) (Get-Text $cr)
    Wait-QuietMinute 8
    $before = Get-Pic; Save-Shot 'before'
    Start-App
    Check 'our clock appears' (Wait-Until { [B]::Ours() -ne [IntPtr]::Zero })
    Start-Sleep -Milliseconds 500
    $ours = [B]::Ours(); $r = Get-Rect $ours
    Check 'exactly over the system clock' ((Get-Text $r) -eq (Get-Text $cr)) (Get-Text $r)
    Check 'system clock paints around us' ([B]::Clips())
    $hit = [B]::WindowFromPoint(([long](($r.T + $r.B) / 2) -shl 32) -bor [long](($r.L + $r.R) / 2))
    Check 'clicks land on our window' ($hit -eq $ours)
    $now = Get-Pic; Save-Shot 'attached'
    $d = Get-Diff $before $now
    Check 'the picture changed' ($d -gt 20) "$d pixels"
    # the corner pixel has no text: it must still show the taskbar itself
    $same = [math]::Abs([int]$before[54] - $now[54]) -lt 24 -and [math]::Abs([int]$before[56] - $now[56]) -lt 24
    Check 'background shows through' $same "before=$($before[54]),$($before[55]),$($before[56]) now=$($now[54]),$($now[55]),$($now[56])"
    Check 'system clock itself untouched' ([W]::IsWindowVisible([B]::SysClock()) -and (Get-Text (Get-Rect ([B]::SysClock()))) -eq (Get-Text $cr))
    Check 'tray icon is put away' ([W]::IconHr($h) -lt 0)

    Send-Click
    Check 'click opens the calendar' (Wait-Until { [W]::OnScreen($pop) })
    $pr = Get-Rect $pop; $wa = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    Check 'calendar sits inside the work area, near the clock' ($pr.R -le $wa.Right -and $pr.B -le $wa.Bottom -and $pr.R -gt $cr.L) (Get-Text $pr)
    Send-Click
    Check 'second click closes it' (Wait-Until { -not [W]::OnScreen($pop) })
    [void][W]::PostMessage($ours, 0x205, [IntPtr]::Zero, [IntPtr]0x140014)
    Check 'right click opens our menu' (Wait-Until { [W]::MenuOf($p.Id) })
    [void][W]::PostKey($h, 0x1B)
    [void](Wait-Until { -not [W]::MenuOf($p.Id) })

    # responsiveness: the taskbar shares its input queue with our clock thread
    Send-Click; [void](Wait-Until { [W]::OnScreen($pop) })
    $ping = 1..50 | ForEach-Object { [B]::PingMs() } | Sort-Object
    Check 'taskbar stays responsive while the calendar is open' ($ping[0] -ge 0 -and $ping[49] -lt 100) ('median={0:N2} max={1:N2} ms' -f $ping[25], $ping[49])
    [void][W]::PostKey($pop, 0x1B); [void](Wait-Until { -not [W]::OnScreen($pop) })

    # layout: someone moves the system clock (as when tray icons come and go); ours must follow
    $tr = Get-Rect ([B]::Tray())
    [void][B]::SetWindowPos([B]::SysClock(), [IntPtr]::Zero, $cr.L - $tr.L - 6, $cr.T - $tr.T, $cr.R - $cr.L, $cr.B - $cr.T, 0x14)
    Check 'follows the system clock when it moves' (Wait-Until { (Get-Rect ([B]::Ours())).L -eq (Get-Rect ([B]::SysClock())).L }) "system at $((Get-Rect ([B]::SysClock())).L), ours at $((Get-Rect ([B]::Ours())).L)"
    [void][B]::SetWindowPos([B]::SysClock(), [IntPtr]::Zero, $cr.L - $tr.L, $cr.T - $tr.T, $cr.R - $cr.L, $cr.B - $cr.T, 0x14)
    Check 'and back' (Wait-Until { (Get-Text (Get-Rect ([B]::Ours()))) -eq (Get-Text $cr) })
    # blinking tray icons make explorer raise the system clock all the time: we must never be uncovered
    Wait-QuietMinute 8
    $ref = Get-Pic; $worst = 0
    for ($i = 0; $i -lt 40; $i++) { [void][B]::SetWindowPos([B]::SysClock(), [IntPtr]::Zero, 0, 0, 0, 0, 0x13); [void][B]::Redraw([B]::SysClock()); Start-Sleep -Milliseconds 15; $worst = [math]::Max($worst, (Get-Diff $ref (Get-Pic))) }
    Check 'never uncovered while the system clock is raised and repainted' ($worst -eq 0) "worst: $worst pixels"
    $w0 = (Get-Rect ([B]::Ours())); [void][B]::SetWindowPos([B]::SysClock(), [IntPtr]::Zero, $cr.L - $tr.L, $cr.T - $tr.T, $cr.R - $cr.L - 10, $cr.B - $cr.T, 0x14)
    [void][W]::PostMessage([B]::Ours(), 0x8001, [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'takes over a new size' (Wait-Until { $o = Get-Rect ([B]::Ours()); $o.R - $o.L -eq $cr.R - $cr.L - 10 })
    [void][B]::SetWindowPos([B]::SysClock(), [IntPtr]::Zero, $cr.L - $tr.L, $cr.T - $tr.T, $cr.R - $cr.L, $cr.B - $cr.T, 0x14)
    [void][W]::PostMessage([B]::Ours(), 0x8001, [IntPtr]::Zero, [IntPtr]::Zero)
    [void](Wait-Until { (Get-Text (Get-Rect ([B]::Ours()))) -eq (Get-Text $cr) })

    # cost
    $p.Refresh()
    Start-Sleep -Seconds 2
    $s = 1..8 | ForEach-Object { $a = [W]::Mcycles($p.Handle); Start-Sleep -Seconds 1; [W]::Mcycles($p.Handle) - $a } | Sort-Object
    Check 'idle CPU while attached' ($s[4] -lt 0.5) ('median {0:N2}, max {1:N2} Mcycles per second' -f $s[4], $s[7])
    $q = Get-Process -Id $p.Id
    Check 'private bytes < 8 MB' ($q.PrivateMemorySize64 -lt 8MB) ('{0:N2} MB' -f ($q.PrivateMemorySize64 / 1MB))
    $g0 = [W]::GetGuiResources($p.Handle, 0)
    for ($i = 0; $i -lt 200; $i++) { [void][W]::PostMessage([B]::Ours(), 0x8001, [IntPtr]::Zero, [IntPtr]::Zero) }
    Start-Sleep -Seconds 3
    $g1 = [W]::GetGuiResources($p.Handle, 0)
    Check 'no GDI leak over 200 repaints' ($g1 - $g0 -le 2) "$g0 -> $g1"

    # our window disappears (explorer restart destroys it): the tray icon must come back
    [void][W]::PostMessage([B]::Ours(), 0x8002, [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'window lost: tray icon returns' (Wait-Until { [B]::Ours() -eq [IntPtr]::Zero -and [W]::IconHr($h) -ge 0 })
    [void][W]::PostMessage($h, [W]::RegisterWindowMessage('TaskbarCreated'), [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'taskbar recreated: attaches again, icon put away' (Wait-Until { [B]::Ours() -ne [IntPtr]::Zero -and [W]::IconHr($h) -lt 0 })

    # normal exit
    [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'exits cleanly' ($p.WaitForExit(3000) -and $p.ExitCode -eq 0)
    Check 'our window is gone, style restored' ([B]::Ours() -eq [IntPtr]::Zero -and -not [B]::Clips())
    Wait-QuietMinute 20
    Start-Sleep -Milliseconds 800
    $base = Get-Pic
    Start-App; [void](Wait-Until { [B]::Ours() -ne [IntPtr]::Zero }); Start-Sleep -Milliseconds 500
    [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); [void]$p.WaitForExit(3000)
    Start-Sleep -Milliseconds 800
    $d = Get-Diff $base (Get-Pic)
    Check 'system clock looks as before after exit' ($d -eq 0) "$d pixels differ"; Save-Shot 'after'

    # crash: killed without any chance to clean up
    Start-App; [void](Wait-Until { [B]::Ours() -ne [IntPtr]::Zero }); Start-Sleep -Milliseconds 500
    $p.Kill(); [void]$p.WaitForExit(3000); Start-Sleep -Milliseconds 800
    Check 'killed: our window is gone' ([B]::Ours() -eq [IntPtr]::Zero)
    $d = Get-Diff $base (Get-Pic)
    Check 'killed: system clock shows again' ($d -eq 0) "$d pixels differ"
    Check 'taskbar alive' ([B]::PingMs() -ge 0)

    # second line: date by default, or the lunar date, or weather (from the cache; a test instance has no server)
    function Set-Weather($ageHours) { New-Item -ItemType Directory -Force (Join-Path $data 'cache') | Out-Null; $t = [long]([DateTime]::UtcNow.AddHours(-$ageHours).ToFileTimeUtc() / 10000); $city = -join [char[]](0x5357, 0x4EAC); $sky = -join [char[]](0x5C0F, 0x96E8); [IO.File]::WriteAllText((Join-Path $data 'cache\weather.txt'), "$t`nauto`n{`"city`":`"$city`",`"weather`":`"$sky`",`"temp`":16}") }
    function Get-Clock($line, $ageHours) {
        Set-Weather $ageHours
        [IO.File]::WriteAllText($ini, "welcomed = on`r`nhotkey = off`r`nchime = off`r`nreplace_clock = on`r`nclock_line = $line`r`n")
        Wait-QuietMinute 8; Start-App; [void](Wait-Until { [B]::Ours() -ne [IntPtr]::Zero }); Start-Sleep -Milliseconds 700
        $pic = Get-Pic; if ($Shot) { Save-Shot "line-$line-$ageHours" }
        $script:minute = (Get-Date).Minute
        [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); [void]$p.WaitForExit(3000); Start-Sleep -Milliseconds 300
        , $pic
    }
    # compare only the second line: the minute may change between two runs
    function Get-Lower($pic) { $w = ($cr.R - $cr.L) * 4; $rows = [int](($cr.B - $cr.T) / 2) - 1; , $pic[0..(54 + $w * $rows - 1)] }
    $date = Get-Lower (Get-Clock 'date' 0); $lunar = Get-Lower (Get-Clock 'lunar' 0)
    $rain = Get-Lower (Get-Clock 'weather' 0); $old = Get-Lower (Get-Clock 'weather' 7)
    $d = Get-Diff $date $lunar
    Check 'lunar replaces the date line' ($d -gt 20) "$d pixels"
    $d = Get-Diff $date $rain
    Check 'weather replaces the date line' ($d -gt 20) "$d pixels"
    $d = Get-Diff $date $old
    Check 'weather older than 6 hours is not shown (date instead)' ($d -eq 0) "$d pixels"

    # setting off: never touches the taskbar
    [IO.File]::WriteAllText($ini, "welcomed = on`r`nhotkey = off`r`nchime = off`r`nreplace_clock = off`r`n")
    Start-App; Start-Sleep -Milliseconds 800
    Check 'off: no clock window, tray icon shown' ([B]::Ours() -eq [IntPtr]::Zero -and [W]::IconHr($h) -ge 0)
    [void][W]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); [void]$p.WaitForExit(3000)
}
finally {
    if ($script:p -and -not $script:p.HasExited) { $script:p.Kill() }
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $data
}
"failed: $script:failed"
exit $script:failed
