# Runs the release exe and checks real behavior. Only touches windows of that process.
# -Shot <file.png> also saves a picture of the popup.
param([string]$Shot)
$ErrorActionPreference = 'Stop'
$exe = if ($env:QD_EXE) { $env:QD_EXE } else { Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\qingdian.exe' }
# Own settings directory: never touches the user's settings, may run next to a normal instance.
$data = Join-Path $env:TEMP "qd-smoke-$PID"
New-Item -ItemType Directory $data | Out-Null
$ini = Join-Path $data 'settings.ini'
[IO.File]::WriteAllText($ini, "chime_volume = 2`r`nchime_quiet = off`r`nwelcomed = on`r`nhotkey = off`r`nfuture_key = keep`r`n")
$exeCopy = Join-Path $data 'qdsmoke.exe'
Copy-Item $exe $exeCopy
$env:QINGDIAN_DATA = $data
# A new file is scanned by the antivirus on first launch (about 150 ms); get that out of the way.
Start-Process $exeCopy -ArgumentList '--chime' -Wait

Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; }
  [StructLayout(LayoutKind.Sequential)] public struct NII { public int cb; public IntPtr hwnd; public uint id; public Guid g; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct NID {
    public int cb; public IntPtr hwnd; public uint id; public uint flags; public uint msg; public IntPtr icon;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=128)] public string tip; public uint state; public uint mask;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=256)] public string info; public uint ver;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] public string title; public uint infoFlags; public Guid g; public IntPtr balloon; }
  [DllImport("user32", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t);
  [DllImport("user32", CharSet=CharSet.Unicode)] public static extern uint RegisterWindowMessage(string s);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr h);
  [DllImport("user32")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr a, IntPtr b);
  [DllImport("user32")] public static extern uint GetGuiResources(IntPtr p, uint f);
  [DllImport("shell32")] public static extern int Shell_NotifyIconGetRect(ref NII n, out RECT r);
  [DllImport("shell32", CharSet=CharSet.Unicode)] public static extern bool Shell_NotifyIconW(uint m, ref NID d);
  public static int IconHr(IntPtr h) { NII n = new NII(); n.cb = Marshal.SizeOf(typeof(NII)); n.hwnd = h; n.id = 1; RECT r; return Shell_NotifyIconGetRect(ref n, out r); }
  public static bool DeleteIcon(IntPtr h) { NID d = new NID(); d.cb = Marshal.SizeOf(typeof(NID)); d.hwnd = h; d.id = 1; return Shell_NotifyIconW(2, ref d); }
  [DllImport("kernel32")] static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);
  public static double Mcycles(IntPtr h) { ulong c; QueryProcessCycleTime(h, out c); return c / 1e6; }
  [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32")] public static extern bool SetProcessDPIAware();
  [DllImport("dwmapi")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int cb);
  public static bool OnScreen(IntPtr h) { int c; DwmGetWindowAttribute(h, 14, out c, 4); return IsWindowVisible(h) && c == 0; }
  public static void Click(IntPtr h) { PostMessage(h, 0x8001, IntPtr.Zero, (IntPtr)0x10201); PostMessage(h, 0x8001, IntPtr.Zero, (IntPtr)0x10400); }
  // Busy-wait at top priority: with Yield the observer itself was descheduled for up to 59 ms and blamed the app.
  public static double OpenMs(IntPtr main, IntPtr popup) { var th = System.Threading.Thread.CurrentThread; var old = th.Priority; th.Priority = System.Threading.ThreadPriority.Highest;
    try { var s = System.Diagnostics.Stopwatch.StartNew(); Click(main);
      while (!OnScreen(popup)) { if (s.ElapsedMilliseconds > 3000) return -1; System.Threading.Thread.SpinWait(200); } return s.Elapsed.TotalMilliseconds; }
    finally { th.Priority = old; } }
  [DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, string l, uint f, uint ms, out IntPtr r);
  // WM_SETTINGCHANGE cannot be posted across processes; it has to be sent.
  public static bool SettingChange(IntPtr h) { IntPtr r; return SendMessageTimeout(h, 0x1A, IntPtr.Zero, "ImmersiveColorSet", 2, 3000, out r) != IntPtr.Zero; }
  public static IntPtr Window(string cls, uint pid) { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, cls, null)) != IntPtr.Zero) { uint q; GetWindowThreadProcessId(h, out q); if (q == pid) return h; } return h; }
  public static bool PostKey(IntPtr h, int vk) { return PostMessage(h, 0x100, (IntPtr)vk, (IntPtr)1); }
  public static bool MenuOf(uint pid) { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, "#32768", null)) != IntPtr.Zero) { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) return true; } return false; }
}
'@

$script:failed = 0
function Check($name, $ok, $note = '') {
    if (-not $ok) { $script:failed++ }
    '{0} {1} {2}' -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $note
}
function Wait-Until([scriptblock]$cond, [int]$ms = 3000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 5 }
    return $false
}
# Queued messages can take seconds to drain; measuring before that blames the wrong phase.
function Wait-Idle {
    for ($i = 0; $i -lt 50; $i++) { $a = [W]::Mcycles($p.Handle); Start-Sleep -Milliseconds 300; if ([W]::Mcycles($p.Handle) - $a -lt 0.02) { return } }
}
# Median of 5 slices: polling shows up in every slice, a stray system broadcast only in one.
function Measure-Idle($sec) { Wait-Idle; $s = 1..5 | ForEach-Object { $a = [W]::Mcycles($p.Handle); Start-Sleep -Milliseconds ($sec * 200); [W]::Mcycles($p.Handle) - $a }; ($s | Sort-Object)[2] * 5 }
function Get-Main { [W]::Window('QingDian.Calendar.Main', $p.Id) }
# S_OK = visible, S_FALSE = registered but folded into the overflow area, negative = not registered.
function Test-Icon { [W]::IconHr($script:h) -ge 0 }

$script:h = [IntPtr]::Zero
$sw = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process $exeCopy -PassThru
try {
    $ok = Wait-Until { $script:h = Get-Main; $script:h -ne [IntPtr]::Zero -and (Test-Icon) }
    Check 'tray icon registered' $ok "($($sw.ElapsedMilliseconds) ms, includes process launch and polling)"
    if (-not $ok) { throw 'no tray icon; the remaining checks would be meaningless' }

    $v2 = [W]::AreDpiAwarenessContextsEqual([W]::GetWindowDpiAwarenessContext($h), [IntPtr](-4))
    Check 'per-monitor v2 DPI' $v2 "dpi=$([W]::GetDpiForWindow($h))"

    $p2 = Start-Process $exeCopy -PassThru
    Check 'second instance exits' ($p2.WaitForExit(3000)) "exit=$($p2.ExitCode)"
    Check 'first instance alive' (-not $p.HasExited)
    $pop0 = [W]::Window('QingDian.Calendar.Popup', $p.Id)
    Check 'second launch opens the calendar' (Wait-Until { [W]::OnScreen($pop0) })
    [void][W]::PostKey($pop0, 0x1B)
    Check 'Esc closes it' (Wait-Until { -not [W]::OnScreen($pop0) })

    [void][W]::DeleteIcon($h)
    Check 'icon removed for test' (-not (Test-Icon))
    [void][W]::PostMessage($h, [W]::RegisterWindowMessage('TaskbarCreated'), [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'icon restored on TaskbarCreated' (Wait-Until { Test-Icon })

    $g0 = [W]::GetGuiResources($p.Handle, 0)
    for ($i = 0; $i -lt 50; $i++) { [void][W]::PostMessage($h, [W]::RegisterWindowMessage('TaskbarCreated'), [IntPtr]::Zero, [IntPtr]::Zero) }
    Wait-Idle
    $g1 = [W]::GetGuiResources($p.Handle, 0)
    Check 'no GDI leak on re-add' ($g1 - $g0 -le 1) "$g0 -> $g1"

    # A stray system broadcast costs about 2 Mcycles; polling would cost far more.
    $mc = Measure-Idle 10
    Check 'idle CPU over 10 s' ($mc -lt 2) ('{0:N2} Mcycles' -f $mc)
    $q = Get-Process -Id $p.Id
    Check 'private bytes < 8 MB' ($q.PrivateMemorySize64 -lt 8MB) ('private={0:N2} MB, working set={1:N2} MB, threads={2}' -f ($q.PrivateMemorySize64 / 1MB), ($q.WorkingSet64 / 1MB), $q.Threads.Count)

    [void][W]::SetProcessDPIAware()
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $pop = [W]::Window('QingDian.Calendar.Popup', $p.Id)
    Check 'popup starts hidden' ($pop -ne [IntPtr]::Zero -and -not [W]::OnScreen($pop))
    $ms = [W]::OpenMs($h, $pop)
    Check 'click opens popup < 50 ms (first)' ($ms -ge 0 -and $ms -lt 50) ('{0:N1} ms' -f $ms)
    $r = New-Object W+RECT
    [void][W]::GetWindowRect($pop, [ref]$r)
    $scr = [Windows.Forms.Screen]::FromHandle($pop)
    $wa = $scr.WorkingArea
    Check 'popup inside work area' ($r.L -ge $wa.Left -and $r.T -ge $wa.Top -and $r.R -le $wa.Right -and $r.B -le $wa.Bottom -and $r.R -gt $r.L) "($($r.L),$($r.T))-($($r.R),$($r.B)) work=$wa"
    Start-Sleep -Milliseconds 300
    $q = Get-Process -Id $p.Id
    Check 'private bytes < 20 MB while open' ($q.PrivateMemorySize64 -lt 20MB) ('private={0:N2} MB' -f ($q.PrivateMemorySize64 / 1MB))
    if ($Shot) {
        $bmp = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
        $gr = [Drawing.Graphics]::FromImage($bmp)
        $gr.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
        $bmp.Save($Shot); $gr.Dispose(); $bmp.Dispose()
    }
    # Interaction checks compare real screen pixels. Skip the clock rows: they change every second.
    $scale = [W]::GetDpiForWindow($pop) / 96.0
    # Positions come from the layout code itself.
    $pos = & (Join-Path $PSScriptRoot "positions.ps1") (($r.B - $r.T) / $scale)
    $clockH = $pos.clock_bottom[1]
    function Get-Pic($top, $bottom) {
        $y0 = [int]($top * $scale); $y1 = [int]($bottom * $scale)
        $bmp = New-Object Drawing.Bitmap ($r.R - $r.L), ($y1 - $y0)
        $gr = [Drawing.Graphics]::FromImage($bmp)
        $gr.CopyFromScreen($r.L, $r.T + $y0, 0, 0, $bmp.Size); $gr.Dispose()
        $ms = New-Object IO.MemoryStream; $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Bmp); $bmp.Dispose()
        [BitConverter]::ToString([Security.Cryptography.SHA1]::Create().ComputeHash($ms.ToArray()))
    }
    function Get-Body { Start-Sleep -Milliseconds 120; Get-Pic $clockH (($r.B - $r.T) / $scale) }
    function Send-Click($x, $y) { $l = [IntPtr](([int]($y * $scale) -shl 16) -bor [int]($x * $scale)); [void][W]::PostMessage($pop, 0x201, [IntPtr]1, $l); [void][W]::PostMessage($pop, 0x202, [IntPtr]0, $l) }
    function Send-Wheel([int]$n) { [void][W]::PostMessage($pop, 0x20A, [IntPtr]([long]($n * 120) -shl 16), [IntPtr]::Zero) }
    # Put the hover where the real mouse is (it may well be over the popup), as Windows would.
    function Reset-Hover {
        $c = [Windows.Forms.Cursor]::Position
        if ($c.X -ge $r.L -and $c.X -lt $r.R -and $c.Y -ge $r.T -and $c.Y -lt $r.B) { [void][W]::PostMessage($pop, 0x200, [IntPtr]::Zero, [IntPtr](($c.Y - $r.T) * 65536 + $c.X - $r.L)) }
        else { [void][W]::PostMessage($pop, 0x2A3, [IntPtr]::Zero, [IntPtr]::Zero) }
    }
    $home0 = Get-Body
    $c0 = Get-Pic 0 $clockH; Start-Sleep -Milliseconds 1300
    Check 'clock ticks' ((Get-Pic 0 $clockH) -ne $c0)
    Check 'nothing else redraws on a tick' ((Get-Body) -eq $home0)
    Send-Wheel -1; $next = Get-Body
    Check 'wheel down shows another month' ($next -ne $home0)
    Send-Wheel 1
    Check 'wheel up returns' ((Get-Body) -eq $home0)
    [void][W]::PostKey($pop, 0x22)
    Check 'PageDown equals wheel down' ((Get-Body) -eq $next)
    [void][W]::PostKey($pop, 0x24)
    Check 'Home returns to today' ((Get-Body) -eq $home0)
    [void][W]::PostKey($pop, 0x25); $left = Get-Body
    Check 'arrow moves the selection' ($left -ne $home0)
    [void][W]::PostKey($pop, 0x27)
    Check 'opposite arrow restores it' ((Get-Body) -eq $home0)
    Send-Click $pos.next[0] $pos.next[1]
    Check 'next button turns the month' ((Get-Body) -ne $home0)
    Send-Click $pos.today[0] $pos.today[1]
    Send-Click 5 5; Start-Sleep -Milliseconds 100
    Reset-Hover
    Check 'today button returns' ((Get-Body) -eq $home0)
    Send-Click $pos.title[0] $pos.title[1]
    Reset-Hover; $months = Get-Body
    Check 'title opens the month picker' ($months -ne $home0)
    [void][W]::PostKey($pop, 0x1B)
    # home0 was taken with the hover reset; compare the same way (the real mouse may be over the popup).
    Reset-Hover
    Check 'Esc in the picker goes back, popup stays' ((Wait-Until { (Get-Body) -eq $home0 } 1000) -and [W]::OnScreen($pop))
    Wait-Idle
    $a = [W]::Mcycles($p.Handle); Start-Sleep -Seconds 5; $perSec = ([W]::Mcycles($p.Handle) - $a) / 5
    Check 'CPU while open < 0.5% of one core' ($perSec -lt 18) ('{0:N1} Mcycles per second' -f $perSec)
    for ($i = 0; $i -lt 300; $i++) { Send-Wheel $(if ($i % 2) { 1 } else { -1 }) }
    Wait-Idle
    Check 'survives 300 fast page turns' ((Get-Body) -eq $home0 -and -not $p.HasExited)

    [W]::Click($h)
    Check 'second click closes popup' (Wait-Until { -not [W]::OnScreen($pop) })

    [void][W]::OpenMs($h, $pop)
    [void][W]::PostKey($pop, 0x1B)
    Check 'Esc closes popup' (Wait-Until { -not [W]::OnScreen($pop) })

    # Same order as a real click on the icon: focus loss first, then button down, then select.
    [void][W]::OpenMs($h, $pop)
    [void][W]::PostMessage($pop, 6, [IntPtr]::Zero, [IntPtr]::Zero)
    [W]::Click($h)
    Start-Sleep -Milliseconds 200
    Check 'click that caused focus loss does not reopen' (-not [W]::OnScreen($pop))
    Start-Sleep -Milliseconds 350
    Check 'next click opens again' ([W]::OpenMs($h, $pop) -ge 0)

    [void][W]::PostMessage($h, 0x1E, [IntPtr]::Zero, [IntPtr]::Zero)
    $sent = [W]::SettingChange($h)
    Start-Sleep -Milliseconds 200
    Check 'survives time and settings change' ($sent -and -not $p.HasExited -and (Test-Icon))
    [void][W]::PostMessage($pop, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    Check 'Alt+F4 only hides' ((Wait-Until { -not [W]::OnScreen($pop) }) -and -not $p.HasExited)

    function Invoke-Cycles($n, $gap = 0) { $t = @(); for ($i = 0; $i -lt $n; $i++) { $t += [W]::OpenMs($h, $pop); [void][W]::PostKey($pop, 0x1B); [void](Wait-Until { -not [W]::OnScreen($pop) }); if ($gap) { Start-Sleep -Milliseconds $gap } }; $t | Sort-Object }
    [void](Invoke-Cycles 10)
    Wait-Idle
    $g0 = [W]::GetGuiResources($p.Handle, 0); $m0 = (Get-Process -Id $p.Id).PrivateMemorySize64
    [void](Invoke-Cycles 100)
    Wait-Idle
    $g1 = [W]::GetGuiResources($p.Handle, 0); $m1 = (Get-Process -Id $p.Id).PrivateMemorySize64
    Check 'no leak over 100 opens' ($g1 - $g0 -le 1 -and $m1 - $m0 -lt 256KB) ('GDI {0} -> {1}, private {2:N2} -> {3:N2} MB' -f $g0, $g1, ($m0 / 1MB), ($m1 / 1MB))
    # Paced like real use: back-to-back opens keep the CPU boosted and hide slow paths.
    $times = Invoke-Cycles 50 300
    Check 'every open < 50 ms' ($times[0] -ge 0 -and $times[49] -lt 50) ('median={0:N1} max={1:N1} ms' -f $times[25], $times[49])
    $mc = Measure-Idle 5
    Check 'idle CPU after popup use' ($mc -lt 2) ('{0:N2} Mcycles' -f $mc)
    $q = Get-Process -Id $p.Id
    Check 'private bytes < 8 MB after closing' ($q.PrivateMemorySize64 -lt 8MB) ('private={0:N2} MB, working set={1:N2} MB' -f ($q.PrivateMemorySize64 / 1MB), ($q.WorkingSet64 / 1MB))

    # lParam low word = WM_CONTEXTMENU; wParam is the anchor point
    [void][W]::PostMessage($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x1007B)
    Check 'context menu opens' (Wait-Until { [W]::MenuOf($p.Id) })
    [void][W]::PostKey($h, 0x1B)
    Check 'Esc closes menu, app stays' ((Wait-Until { -not [W]::MenuOf($p.Id) }) -and -not $p.HasExited)

    # Drive the real menu by keyboard. Arrow keys skip separators and wrap around.
    function Invoke-Menu([int[]]$keys) {
        [void][W]::PostMessage($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x1007B)
        [void](Wait-Until { [W]::MenuOf($p.Id) })
        foreach ($k in $keys) { [void][W]::PostKey($h, $k) }
        if ($keys[-1] -eq 0x0D) { [void](Wait-Until { -not [W]::MenuOf($p.Id) }) }
        Start-Sleep -Milliseconds 150
    }
    function Get-Ini($key) { ([IO.File]::ReadAllLines($ini) | Where-Object { $_ -like "$key = *" }) -replace '.* = ', '' }
    function Get-Players { @(Get-Process qdsmoke -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $p.Id }) }
    $DOWN = 0x28; $UP = 0x26; $ENTER = 0x0D; $RIGHT = 0x27
    Invoke-Menu $DOWN, $DOWN, $ENTER
    Check 'menu turns the chime off and saves' ((Get-Ini 'chime') -eq 'off')
    Invoke-Menu $DOWN, $DOWN, $ENTER
    Check 'menu turns it back on' ((Get-Ini 'chime') -eq 'on')
    Check 'unknown setting survives saving' ((Get-Ini 'future_key') -eq 'keep')
    # Submenu: the third item, Right enters it with its first entry selected; second entry = every half hour.
    Invoke-Menu $DOWN, $DOWN, $DOWN, $RIGHT, $DOWN, $ENTER
    Check 'submenu switches to half hours' ((Get-Ini 'chime_half_hour') -eq 'on')
    # Skin submenu, fourth from the bottom; entries: auto, navy, red, ...
    Invoke-Menu $UP, $UP, $UP, $UP, $RIGHT, $DOWN, $DOWN, $ENTER
    Check 'skin submenu picks red and saves' ((Get-Ini 'skin') -eq 'red')
    Invoke-Menu $UP, $UP, $UP, $UP, $RIGHT, $ENTER
    Check 'and back to following the system' ((Get-Ini 'skin') -eq 'auto')
    Invoke-Menu $UP, $UP, $UP, $UP, $UP, $ENTER
    Check 'preview starts the player' (Wait-Until { (Get-Players).Count -eq 1 } 2000)
    $first = (Get-Players)[0].Id
    Invoke-Menu $UP, $UP, $UP, $UP, $UP, $ENTER
    Check 'second preview replaces the first' ((Wait-Until { (Get-Players).Count -eq 1 -and (Get-Players)[0].Id -ne $first } 2000))
    Check 'player finishes by itself' (Wait-Until { (Get-Players).Count -eq 0 } 8000)
    $q = Get-Process -Id $p.Id
    Check 'main process loaded no audio or network' (-not ($q.Modules | Where-Object { $_.ModuleName -match 'winmm|AudioSes|MMDevAPI|sapi|winhttp' })) ('private={0:N2} MB' -f ($q.PrivateMemorySize64 / 1MB))
    Invoke-Menu $DOWN, $ENTER
    Check 'menu opens the calendar' (Wait-Until { [W]::OnScreen($pop) })
    [void][W]::PostKey($pop, 0x1B)
    $mc = Measure-Idle 5
    Check 'idle CPU with the chime armed' ($mc -lt 2) ('{0:N2} Mcycles' -f $mc)
    Invoke-Menu $UP, $UP, $UP, $UP, $UP, $ENTER
    [void](Wait-Until { (Get-Players).Count -eq 1 } 2000)
    Invoke-Menu $UP, $ENTER
    Check 'Exit menu item quits' ($p.WaitForExit(3000)) "exit=$($p.ExitCode)"
    Check 'icon removed after exit' (-not (Test-Icon))
    Check 'exit stops the sound' (Wait-Until { (Get-Players).Count -eq 0 } 500)
}
finally {
    if (-not $p.HasExited) { $p.Kill() }
    Get-Process qdsmoke -ErrorAction SilentlyContinue | Stop-Process -Force -Confirm:$false
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $data
}

$vi = (Get-Item $exe).VersionInfo
Check 'version info' ($vi.FileVersion -eq '0.1.0' -and $vi.FileDescription -eq (-join [char[]](0x8F7B, 0x70B9, 0x65E5, 0x5386))) "$($vi.FileDescription) $($vi.FileVersion)"
"failed: $script:failed"
exit $script:failed
