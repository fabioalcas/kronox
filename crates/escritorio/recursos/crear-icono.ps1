# Dibuja el ícono propio de Mi Remoto: una pantalla con una flecha de ratón.
# Uso: powershell -File crear-icono.ps1   (crea icono.png e icono.ico aquí mismo)
Add-Type -AssemblyName System.Drawing

function New-IconPng([int]$lado) {
    $bmp = New-Object Drawing.Bitmap $lado, $lado
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.ScaleTransform($lado / 64, $lado / 64)
    $azul = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(31, 95, 191))
    $blanco = [Drawing.Brushes]::White

    function Add-Redondo($pincel, $x, $y, $w, $h, $r) {
        $p = New-Object Drawing.Drawing2D.GraphicsPath
        $d = 2 * $r
        $p.AddArc($x, $y, $d, $d, 180, 90)
        $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
        $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
        $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
        $p.CloseFigure()
        $g.FillPath($pincel, $p)
    }
    Add-Redondo $azul 1 1 62 62 13
    Add-Redondo $blanco 10 13 44 31 4
    Add-Redondo $blanco 22 48 20 4 2
    $flecha = [Drawing.PointF[]]@('26,18', '26,37', '30.5,33', '34,40', '37.5,38.3', '34.2,31.5', '40,31' | ForEach-Object {
        $c = $_ -split ','; New-Object Drawing.PointF ([float]$c[0]), ([float]$c[1]) })
    $g.FillPolygon($azul, $flecha)
    $g.Dispose()
    $m = New-Object IO.MemoryStream
    $bmp.Save($m, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $m.ToArray()
}

$lados = 16, 20, 24, 32, 48, 64, 256
$imagenes = @{}
foreach ($l in $lados) { $imagenes[$l] = New-IconPng $l }
[IO.File]::WriteAllBytes("$PSScriptRoot\icono.png", $imagenes[256])

$w = New-Object IO.BinaryWriter ([IO.File]::Create("$PSScriptRoot\icono.ico"))
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$lados.Count)
$inicio = 6 + 16 * $lados.Count
foreach ($l in $lados) {
    $b = [byte]($l % 256)
    $w.Write($b); $w.Write($b); $w.Write([uint16]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$imagenes[$l].Length); $w.Write([uint32]$inicio)
    $inicio += $imagenes[$l].Length
}
foreach ($l in $lados) { $w.Write([byte[]]$imagenes[$l]) }
$w.Close()
