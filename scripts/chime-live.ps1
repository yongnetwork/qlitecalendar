# Waits for a real hour/half-hour boundary and records when the player process starts
# and whether the sound card really outputs something. Uses its own settings directory.
#   chime-live.ps1 -Sound cuckoo -Settings "chime_quiet = on" -Until 23:01
# Safe to run next to a normal instance: own mutex, own settings, own copy of the exe.
param([string]$Sound = 'cuckoo', [string]$Settings = '', [string]$Until = '', [string]$Shot = '')
$ErrorActionPreference = 'Stop'
$exe = Join-Path (Split-Path $PSScriptRoot -Parent) 'target\release\qingdian.exe'
Add-Type @'
using System; using System.Runtime.InteropServices;
[Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator { int f0(); [PreserveSig] int GetDefaultAudioEndpoint(int flow, int role, out IMMDevice d); }
[Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice { [PreserveSig] int Activate(ref Guid id, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }
[Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAudioMeterInformation { [PreserveSig] int GetPeakValue(out float p); }
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMEnum { }
public static class Meter {
  static IAudioMeterInformation m;
  public static int Open() { IMMDevice d; int hr = ((IMMDeviceEnumerator)new MMEnum()).GetDefaultAudioEndpoint(0, 1, out d); if (hr != 0) return hr;
    Guid g = typeof(IAudioMeterInformation).GUID; object o; hr = d.Activate(ref g, 23, IntPtr.Zero, out o); if (hr == 0) m = (IAudioMeterInformation)o; return hr; }
  public static float Peak() { float p = 0; if (m != null) m.GetPeakValue(out p); return p; }
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  public static IntPtr Window(string cls, uint pid) { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, cls, null)) != IntPtr.Zero) { uint q; GetWindowThreadProcessId(h, out q); if (q == pid) return h; } return h; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; }
  [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32")] public static extern bool SetProcessDPIAware();
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@
$dir = Join-Path $env:TEMP "qd-live-$PID"
New-Item -ItemType Directory $dir | Out-Null
Copy-Item $exe (Join-Path $dir 'qdlive.exe'); $exe = Join-Path $dir 'qdlive.exe'
$base = "chime = on`r`nchime_half_hour = on`r`nchime_quiet = off`r`nchime_mute_locked = off`r`nchime_mute_fullscreen = off`r`nchime_volume = 2`r`nchime_sound = $Sound`r`n"
[IO.File]::WriteAllText((Join-Path $dir 'settings.ini'), $base + $Settings.Replace(';', "`r`n"))
$end = if ($Until) { [datetime]::Today.Add([timespan]::Parse($Until)) } else { $n = Get-Date; $n.AddMinutes(30 - $n.Minute % 30).AddSeconds(20 - $n.Second) }
if ($end -lt (Get-Date)) { $end = $end.AddDays(1) }
"audio endpoint hr=0x{0:X8}, waiting until {1:HH:mm:ss}" -f [Meter]::Open(), $end
$env:QINGDIAN_DATA = $dir
$p = Start-Process $exe -PassThru
$null = $p.Handle   # keeps the exit code readable after the process is gone
Start-Sleep -Milliseconds 500
$h = [Meter]::Window('QingDian.Calendar.Main', $p.Id)
try {
    $seen = @{}; $peaks = @{}; $quietPeak = 0.0
    while ((Get-Date) -lt $end -and -not $p.HasExited) {
        $kids = @(Get-Process qdlive -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $p.Id })
        $pk = [Meter]::Peak()
        foreach ($k in $kids) {
            if (-not $seen.ContainsKey($k.Id)) { $seen[$k.Id] = @{ Start = $k.StartTime; Last = Get-Date; Peak = 0.0; Proc = $k; Mem = 0 }; 'player seen at {0:HH:mm:ss.fff}' -f $k.StartTime }
            $e = $seen[$k.Id]; $e.Last = Get-Date; $e.Peak = [math]::Max($e.Peak, $pk)
            $e.Mem = [math]::Max($e.Mem, $k.PrivateMemorySize64)
        }
        if (-not $kids) { $quietPeak = [math]::Max($quietPeak, $pk) }
        $now = Get-Date; $near = ($now.Minute % 30 -eq 29 -and $now.Second -ge 55) -or ($now.Minute % 30 -eq 0)
        Start-Sleep -Milliseconds $(if ($kids -or $near) { 10 } else { 500 })
    }
    # Report first, look at the process after: it may have been closed from its tray menu.
    $exited = $p.HasExited
    if ($exited) { 'PROCESS EXITED EARLY at {0:HH:mm:ss}, exit code 0x{1:X8} (0 = normal exit, e.g. tray menu)' -f $p.ExitTime, $p.ExitCode }
    if (-not $exited) { $q = Get-Process -Id $p.Id }
    if (-not $exited) { 'cpu time over the whole run: {0:N0} ms' -f $q.TotalProcessorTime.TotalMilliseconds }
    if ($Shot -and -not $exited) {
        [void][Meter]::SetProcessDPIAware(); Add-Type -AssemblyName System.Drawing
        [void][Meter]::PostMessage($h, 0x8001, [IntPtr]::Zero, [IntPtr]0x10401); Start-Sleep -Milliseconds 600
        $w = [Meter]::Window('QingDian.Calendar.Popup', $p.Id); $r = New-Object Meter+RECT; [void][Meter]::GetWindowRect($w, [ref]$r)
        $bmp = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $gr = [Drawing.Graphics]::FromImage($bmp); $gr.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size); $bmp.Save($Shot)
    }
    foreach ($e in $seen.Values) { 'CHIME started {0:HH:mm:ss.fff}, alive ~{1:N1} s, output peak {2:N5}, player private {3:N1} MB' -f $e.Start, ($e.Last - $e.Start).TotalSeconds, $e.Peak, ($e.Mem / 1MB) }
    "chimes: $($seen.Count); peak while silent: {0:N5}" -f $quietPeak
    if (-not $exited) { 'main process: private {0:N2} MB, dlls {1}, winmm loaded: {2}' -f ($q.PrivateMemorySize64 / 1MB), $q.Modules.Count, [bool]($q.Modules | Where-Object { $_.ModuleName -eq 'winmm.dll' }) }
}
finally {
    [void][Meter]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $p.WaitForExit(3000)) { $p.Kill() }
    Remove-Item -Recurse -Force $dir
}
