# Hace los iconos de KRONOX a partir de logo.jpeg: el símbolo, sin el texto.
# Uso: powershell -File crear-icono.ps1   (crea icono.ico y los .png aquí mismo)
Add-Type -AssemblyName System.Drawing
$logo = [Drawing.Image]::FromFile("$PSScriptRoot\logo.jpeg")
$fondo = [Drawing.Color]::FromArgb(21, 23, 25)
$blanco = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(236, 238, 238))
# El azul del logo no se distingue del fondo en tamaños pequeños: ahí va más claro.
$azul = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(72, 104, 160))

function Add-Figura($g, $pincel, [string]$puntos) {
    $p = [Drawing.PointF[]]@($puntos -split ' ' | ForEach-Object {
            $c = $_ -split ','; New-Object Drawing.PointF ([float]$c[0]), ([float]$c[1]) })
    $g.FillPolygon($pincel, $p)
}

function New-IconPng([int]$lado, [bool]$sencillo = $lado -lt 48) {
    $bmp = New-Object Drawing.Bitmap $lado, $lado
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.InterpolationMode = 'HighQualityBicubic'
    $g.PixelOffsetMode = 'HighQuality'
    $d = [float]($lado * 0.36)
    $forma = New-Object Drawing.Drawing2D.GraphicsPath
    $forma.AddArc(0, 0, $d, $d, 180, 90)
    $forma.AddArc($lado - $d, 0, $d, $d, 270, 90)
    $forma.AddArc($lado - $d, $lado - $d, $d, $d, 0, 90)
    $forma.AddArc(0, $lado - $d, $d, $d, 90, 90)
    $forma.CloseFigure()
    $g.FillPath((New-Object Drawing.SolidBrush $fondo), $forma)
    if (-not $sencillo) {
        # El símbolo del logo tal cual: ocupa de 566,422 a 1473,1329.
        $borde = 100
        $de = New-Object Drawing.RectangleF (566 - $borde), (422 - $borde), (907 + 2 * $borde), (907 + 2 * $borde)
        $escala = $lado / $de.Width
        $pincel = New-Object Drawing.TextureBrush $logo
        $pincel.TranslateTransform(-$de.X * $escala, -$de.Y * $escala)
        $pincel.ScaleTransform($escala, $escala)
        $g.FillPath($pincel, $forma)
    } else {
        # El mismo dibujo sin los circuitos, que aquí solo ensucian.
        $escala = $lado / 940
        $g.ScaleTransform($escala, $escala)
        $g.TranslateTransform(-478, -355)
        Add-Figura $g $azul '600,585 797,400 797,500 690,610 690,1200 600,1251'
        Add-Figura $g $blanco '690,610 797,470 797,690 690,790'
        Add-Figura $g $blanco '690,830 933,558 1389,398 925,878 1055,1010 1015,1110 900,1070 797,950 797,1251 690,1251'
        Add-Figura $g $blanco '1075,1010 1330,1110 1235,1150 1320,1235 1265,1290 1180,1205 1140,1290'
    }
    $g.Dispose()
    $m = New-Object IO.MemoryStream
    $bmp.Save($m, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $m.ToArray()
}

$lados = 16, 20, 24, 32, 40, 48, 64, 128, 256
$imagenes = @{}
foreach ($l in $lados) { $imagenes[$l] = New-IconPng $l }
# Las ventanas no suavizan al encoger: cada tamaño va ya hecho.
[IO.File]::WriteAllBytes("$PSScriptRoot\icono.png", (New-IconPng 48 $true))
foreach ($l in 80, 120, 160) { [IO.File]::WriteAllBytes("$PSScriptRoot\logo-$l.png", (New-IconPng $l)) }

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
$logo.Dispose()
