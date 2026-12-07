# Draws assets\icons\app.ico from the mini program logo geometry (images/logo.svg).
# Small sizes drop the inner ring and enlarge the tiles so they stay readable.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$outDir = Join-Path $root 'assets\icons'
New-Item -ItemType Directory -Force $outDir | Out-Null

function New-RoundPath([single]$x, [single]$y, [single]$w, [single]$r) {
    $p = New-Object Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $w - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $w - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-LogoPng([int]$size) {
    $ss = if ($size -ge 128) { 2 } else { 8 }
    $n = $size * $ss
    $big = New-Object Drawing.Bitmap $n, $n
    $g = [Drawing.Graphics]::FromImage($big)
    $g.SmoothingMode = 'AntiAlias'
    $k = $n / 1024.0
    $rect = New-Object Drawing.RectangleF 0, 0, $n, $n
    $bg = New-Object Drawing.Drawing2D.LinearGradientBrush $rect, ([Drawing.Color]::FromArgb(43, 76, 155)), ([Drawing.Color]::FromArgb(23, 37, 84)), 45
    $g.FillPath($bg, (New-RoundPath 0 0 $n (236 * $k)))

    if ($size -le 48) { $tile = 310; $gap = 64 } else { $tile = 222; $gap = 56 }
    $a = (1024 - 2 * $tile - $gap) / 2
    $b = $a + $tile + $gap
    $r = $tile * 0.288
    $white = [Drawing.Brushes]::White
    foreach ($pt in @(@($a, $a), @($a, $b), @($b, $b))) {
        $g.FillPath($white, (New-RoundPath ($pt[0] * $k) ($pt[1] * $k) ($tile * $k) ($r * $k)))
    }
    $green = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(7, 193, 96))
    $g.FillEllipse($green, [single]($b * $k), [single]($a * $k), [single]($tile * $k), [single]($tile * $k))
    $cx = $b + $tile / 2; $cy = $a + $tile / 2
    if ($size -gt 48) {
        $pen = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(140, 255, 255, 255)), ([single](18 * $k))
        $g.DrawEllipse($pen, [single](($cx - 50) * $k), [single](($cy - 50) * $k), [single](100 * $k), [single](100 * $k))
        $dot = 25
    } else { $dot = 55 }
    $g.FillEllipse($white, [single](($cx - $dot) * $k), [single](($cy - $dot) * $k), [single](2 * $dot * $k), [single](2 * $dot * $k))
    $g.Dispose()

    $bmp = New-Object Drawing.Bitmap $size, $size
    $g2 = [Drawing.Graphics]::FromImage($bmp)
    $g2.InterpolationMode = 'HighQualityBicubic'
    $g2.PixelOffsetMode = 'HighQuality'
    $g2.DrawImage($big, 0, 0, $size, $size)
    $g2.Dispose(); $big.Dispose()
    $ms = New-Object IO.MemoryStream
    $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    return , $ms.ToArray()
}

$sizes = 16, 20, 24, 32, 40, 48, 256
$pngs = @{}
foreach ($s in $sizes) { $pngs[$s] = New-LogoPng $s }

$fs = [IO.File]::Create((Join-Path $outDir 'app.ico'))
$w = New-Object IO.BinaryWriter $fs
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
foreach ($s in $sizes) {
    $dim = [byte]($s % 256)
    $w.Write($dim); $w.Write($dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$s].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$s].Length
}
foreach ($s in $sizes) { $w.Write([byte[]]$pngs[$s]) }
$w.Close()
"app.ico: $offset bytes"
