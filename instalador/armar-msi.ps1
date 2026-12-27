# Arma KRONOX.msi, para repartir la app por directiva de grupo (GPO).
# Usa solo lo que trae Windows: Windows Installer y makecab. Lo llama armar.ps1.
param(
    [Parameter(Mandatory)][string]$Programa,
    [Parameter(Mandatory)][string]$Asistente,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Destino
)
$ErrorActionPreference = 'Stop'

# No cambiarlo nunca: así cada .msi reconoce al anterior y lo actualiza.
$familia = '{B1B0B5A4-0E0C-4C1B-9F0E-6D1B7C3E52A8}'
$inno = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{6E0F3A52-6C0B-4B63-9E55-2B4D0B7A9C31}_is1'

$raiz = (Resolve-Path "$PSScriptRoot\..").Path
$medio = "$raiz\target\instalador\msi"
if (Test-Path $medio) { Remove-Item $medio -Recurse -Force }
New-Item -ItemType Directory -Force $medio | Out-Null
$exe = Get-Item $Programa

# El mismo programa da siempre el mismo producto; otro programa, otro.
$huella = (Get-FileHash $exe.FullName -Algorithm SHA256).Hash
$sha = [Security.Cryptography.SHA256]::Create()
$bytes = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes("MiRemoto|$Version|$huella"))
$producto = ([guid][byte[]]$bytes[0..15]).ToString('B').ToUpper()

# ---------- El programa, comprimido ----------
Copy-Item $exe.FullName "$medio\Programa"
Copy-Item $Asistente "$medio\Instalador"
@"
.OPTION EXPLICIT
.Set CabinetNameTemplate=programa.cab
.Set DiskDirectoryTemplate="$medio"
.Set CompressionType=LZX
.Set CompressionMemory=21
.Set MaxDiskSize=0
.Set Cabinet=on
.Set Compress=on
.Set RptFileName=nul
.Set InfFileName=nul
"$medio\Programa" Programa
"$medio\Instalador" Instalador
"@ | Set-Content "$medio\programa.ddf" -Encoding Default
& "$env:SystemRoot\System32\makecab.exe" /V0 /F "$medio\programa.ddf" | Out-Null
if ($LASTEXITCODE -or -not (Test-Path "$medio\programa.cab")) { throw 'makecab no pudo comprimir el programa' }

# ---------- La base de datos ----------
$instalador = New-Object -ComObject WindowsInstaller.Installer
function Invoke-Com($objeto, $nombre, $tipo, $datos) {
    $objeto.GetType().InvokeMember($nombre, $tipo, $null, $objeto, $datos)
}
if (Test-Path $Destino) { Remove-Item $Destino -Force }
$base = Invoke-Com $instalador 'OpenDatabase' 'InvokeMethod' @($Destino, 3)

function Invoke-Orden($orden, $datos, $flujo) {
    $vista = Invoke-Com $base 'OpenView' 'InvokeMethod' @($orden)
    $registro = $null
    if ($datos) {
        $registro = Invoke-Com $instalador 'CreateRecord' 'InvokeMethod' @($datos.Count)
        for ($i = 0; $i -lt $datos.Count; $i++) {
            $dato = $datos[$i]
            if ($null -eq $dato) { continue }
            if ($flujo -eq $i + 1) { Invoke-Com $registro 'SetStream' 'InvokeMethod' @(($i + 1), $dato) | Out-Null }
            elseif ($dato -is [int]) { Invoke-Com $registro 'IntegerData' 'SetProperty' @(($i + 1), $dato) | Out-Null }
            else { Invoke-Com $registro 'StringData' 'SetProperty' @(($i + 1), [string]$dato) | Out-Null }
        }
    }
    Invoke-Com $vista 'Execute' 'InvokeMethod' @($registro) | Out-Null
    Invoke-Com $vista 'Close' 'InvokeMethod' $null | Out-Null
}

# Tabla, columnas (las del SDK de Windows), cuántas forman la llave, y filas.
function Add-Tabla($nombre, $columnas, $llaves, $filas, $flujo) {
    $solas = $columnas | ForEach-Object { '`' + ($_ -split ' ')[0] + '`' }
    $tipos = $columnas | ForEach-Object { $c, $t = $_ -split ' ', 2; "``$c`` $t" }
    Invoke-Orden "CREATE TABLE ``$nombre`` ($($tipos -join ', ') PRIMARY KEY $($solas[0..($llaves - 1)] -join ', '))"
    $huecos = ($columnas | ForEach-Object { '?' }) -join ', '
    foreach ($fila in $filas) {
        if ($fila.Count -ne $columnas.Count) { throw "Fila incompleta en ${nombre}: $fila" }
        Invoke-Orden "INSERT INTO ``$nombre`` ($($solas -join ', ')) VALUES ($huecos)" $fila $flujo
    }
}

# Para las tildes: textos en Windows-1252.
[IO.File]::WriteAllText("$medio\_ForceCodepage.idt", "`r`n`r`n1252`t_ForceCodepage`r`n", [Text.Encoding]::ASCII)
Invoke-Com $base 'Import' 'InvokeMethod' @($medio, '_ForceCodepage.idt') | Out-Null

$texto = 'CHAR(255)'
$fijo = 'CHAR(255) NOT NULL'
$llave = 'CHAR(72) NOT NULL'

Add-Tabla 'Property' @("Property $llave", 'Value LONGCHAR NOT NULL LOCALIZABLE') 1 @(
    , @('ProductCode', $producto)
    , @('UpgradeCode', $familia)
    , @('ProductName', 'KRONOX')
    , @('ProductVersion', $Version)
    , @('ProductLanguage', '3082')
    , @('Manufacturer', 'KRONOX')
    , @('ALLUSERS', '1')
    , @('ARPPRODUCTICON', 'icono.ico')
    , @('ARPNOMODIFY', '1')
    # Lo que se puede cambiar al repartirlo. Ver instalador\README.md.
    , @('ARRANQUE', '1')
    , @('ICONO', '1')
    # RED no tiene valor: así, al actualizar, queda como estaba.
    , @('SecureCustomProperties', 'ARRANQUE;ICONO;RED;REDANTES;ANTERIOR;MASNUEVA;CONINNO')
    # 1: sin punto de restauración, que tardaba más que todo lo demás junto.
    # 2 y 4: sin volver a contar espacio ni avisar de cada paso.
    , @('MSIFASTINSTALL', '7')
    # La app y el servicio los cierra este paquete, sin preguntar.
    , @('MSIRESTARTMANAGERCONTROL', 'Disable')
)
Add-Tabla 'Directory' @("Directory $llave", 'Directory_Parent CHAR(72)', 'DefaultDir CHAR(255) NOT NULL LOCALIZABLE') 1 @(
    , @('TARGETDIR', $null, 'SourceDir')
    , @('ProgramFiles64Folder', 'TARGETDIR', '.')
    , @('CARPETA', 'ProgramFiles64Folder', 'MIREMOTO|Mi Remoto')
    , @('ProgramMenuFolder', 'TARGETDIR', '.')
    , @('DesktopFolder', 'TARGETDIR', '.')
)
# 256: de 64 bits. 4: la marca es un valor del registro.
Add-Tabla 'Component' @("Component $llave", 'ComponentId CHAR(38)', "Directory_ $llave", 'Attributes SHORT NOT NULL', 'Condition CHAR(255)', 'KeyPath CHAR(72)') 1 @(
    , @('Programa', '{3C1C0D52-7F0B-4E0E-8B34-5C6B8D0F1E01}', 'CARPETA', 256, $null, 'Programa')
    , @('Arranque', '{3C1C0D52-7F0B-4E0E-8B34-5C6B8D0F1E02}', 'CARPETA', 260, 'ARRANQUE <> "0"', 'Arranque')
    , @('Icono', '{3C1C0D52-7F0B-4E0E-8B34-5C6B8D0F1E03}', 'CARPETA', 260, 'ICONO <> "0"', 'Icono')
)
Add-Tabla 'Feature' @('Feature CHAR(38) NOT NULL', 'Feature_Parent CHAR(38)', 'Title CHAR(64) LOCALIZABLE', 'Description CHAR(255) LOCALIZABLE', 'Display SHORT', 'Level SHORT NOT NULL', 'Directory_ CHAR(72)', 'Attributes SHORT NOT NULL') 1 @(
    , @('Todo', $null, 'KRONOX', $null, 1, 1, 'CARPETA', 0)
)
Add-Tabla 'FeatureComponents' @('Feature_ CHAR(38) NOT NULL', "Component_ $llave") 2 @(
    , @('Todo', 'Programa')
    , @('Todo', 'Arranque')
    , @('Todo', 'Icono')
)
$v = $exe.VersionInfo
$versionExe = '{0}.{1}.{2}.{3}' -f $v.FileMajorPart, $v.FileMinorPart, $v.FileBuildPart, $v.FilePrivatePart
Add-Tabla 'File' @("File $llave", "Component_ $llave", 'FileName CHAR(255) NOT NULL LOCALIZABLE', 'FileSize LONG NOT NULL', 'Version CHAR(72)', 'Language CHAR(20)', 'Attributes SHORT', 'Sequence SHORT NOT NULL') 1 @(
    , @('Programa', 'Programa', 'MiRemoto.exe', [int]$exe.Length, $versionExe, '0', 512, 1)
    # Para poder llevar esta versión a otro equipo desde una sesión.
    , @('Instalador', 'Programa', 'MIREMO~1.EXE|MiRemoto-Instalador.exe', [int](Get-Item $Asistente).Length, $null, $null, 512, 2)
)
Add-Tabla 'Media' @('DiskId SHORT NOT NULL', 'LastSequence SHORT NOT NULL', 'DiskPrompt CHAR(64) LOCALIZABLE', 'Cabinet CHAR(255)', 'VolumeLabel CHAR(32)', 'Source CHAR(72)') 1 @(
    , @(1, 2, $null, '#programa.cab', $null, $null)
)
Add-Tabla 'Icon' @("Name $llave", 'Data OBJECT NOT NULL') 1 @(
    , @('icono.ico', "$raiz\crates\escritorio\recursos\icono.ico")
) 2
Add-Tabla 'Shortcut' @("Shortcut $llave", "Directory_ $llave", 'Name CHAR(128) NOT NULL LOCALIZABLE', "Component_ $llave", "Target $llave", "Arguments $texto", 'Description CHAR(255) LOCALIZABLE', 'Hotkey SHORT', 'Icon_ CHAR(72)', 'IconIndex SHORT', 'ShowCmd SHORT', 'WkDir CHAR(72)') 1 @(
    , @('Menu', 'ProgramMenuFolder', 'KRONOX', 'Programa', '[#Programa]', $null, $null, $null, $null, $null, $null, 'CARPETA')
    , @('Escritorio', 'DesktopFolder', 'KRONOX', 'Icono', '[#Programa]', $null, $null, $null, $null, $null, $null, 'CARPETA')
)
# 2: HKEY_LOCAL_MACHINE
Add-Tabla 'Registry' @("Registry $llave", 'Root SHORT NOT NULL', 'Key CHAR(255) NOT NULL LOCALIZABLE', 'Name CHAR(255) LOCALIZABLE', 'Value LONGCHAR LOCALIZABLE', "Component_ $llave") 1 @(
    , @('Msi', 2, 'SOFTWARE\MiRemoto', 'Msi', '[ProductVersion]', 'Programa')
    , @('Icono', 2, 'SOFTWARE\MiRemoto', 'MsiIcono', '1', 'Icono')
    , @('Arranque', 2, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Run', 'MiRemoto', '"[#Programa]" --inicio', 'Arranque')
)
# Si estaba puesto con el instalador normal, este toma su lugar: que no quede
# dos veces en la lista de programas. Los ajustes y el número se conservan.
Add-Tabla 'RemoveRegistry' @("RemoveRegistry $llave", 'Root SHORT NOT NULL', 'Key CHAR(255) NOT NULL LOCALIZABLE', 'Name CHAR(255) LOCALIZABLE', "Component_ $llave") 1 @(
    , @('ArranqueAntes', 2, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Run', 'MiRemoto', 'Programa')
    , @('Inno', 2, $inno, '-', 'Programa')
)
Add-Tabla 'RemoveFile' @("FileKey $llave", "Component_ $llave", 'FileName CHAR(255) LOCALIZABLE', "DirProperty $llave", 'InstallMode SHORT NOT NULL') 1 @(
    , @('InnoExe', 'Programa', 'unins000.exe', 'CARPETA', 1)
    , @('InnoDat', 'Programa', 'unins000.dat', 'CARPETA', 1)
    , @('InnoMsg', 'Programa', 'unins000.msg', 'CARPETA', 1)
    # Los accesos directos con el nombre de antes de la 0.9.5.
    , @('MenuAntes', 'Programa', 'MIREMO~1.LNK|Mi Remoto.lnk', 'ProgramMenuFolder', 1)
    , @('EscritorioAntes', 'Programa', 'MIREMO~1.LNK|Mi Remoto.lnk', 'DesktopFolder', 1)
)
Add-Tabla 'AppSearch' @("Property $llave", "Signature_ $llave") 2 @(
    , @('CONINNO', 'Inno')
    , @('REDANTES', 'RedAntes')
)
# Vacía, pero Windows la pide para poder buscar.
Add-Tabla 'Signature' @("Signature $llave", "FileName $fijo", 'MinVersion CHAR(20)', 'MaxVersion CHAR(20)', 'MinSize LONG', 'MaxSize LONG', 'MinDate LONG', 'MaxDate LONG', "Languages $texto") 1 @()
# 2: un valor cualquiera. 16: en la parte de 64 bits.
Add-Tabla 'RegLocator' @("Signature_ $llave", 'Root SHORT NOT NULL', "Key $fijo", "Name $texto", 'Type SHORT') 1 @(
    , @('Inno', 2, $inno, 'UninstallString', 18)
    , @('RedAntes', 2, 'SOFTWARE\MiRemoto', 'Programa', 18)
)
# 256: incluye la versión mínima. 2: solo mirar.
Add-Tabla 'Upgrade' @('UpgradeCode CHAR(38) NOT NULL', 'VersionMin CHAR(20)', 'VersionMax CHAR(20)', "Language $texto", 'Attributes LONG NOT NULL', "Remove $texto", "ActionProperty $llave") 5 @(
    , @($familia, '0.0.0', $Version, $null, 768, $null, 'ANTERIOR')
    , @($familia, $Version, $null, $null, 2, $null, 'MASNUEVA')
)
# 18: abrir el programa instalado. 1024 + 2048: como el sistema. 64: seguir
# aunque falle. 256: solo si hay que deshacer. 19: parar con un mensaje.
# 50: un programa de Windows. 210: abrir la app instalada sin esperarla.
$cerrar = '-NoProfile -NonInteractive -WindowStyle Hidden -Command "Get-Process MiRemoto -ErrorAction SilentlyContinue | Where-Object Path -eq ''[CARPETA]MiRemoto.exe'' | Stop-Process -Force"'
Add-Tabla 'CustomAction' @("Action $llave", 'Type SHORT NOT NULL', 'Source CHAR(72)', "Target $texto") 1 @(
    , @('NoVolverAtras', 19, $null, 'Ya hay una versión más nueva de KRONOX en este equipo.')
    , @('Cerrar', 114, 'POWERSHELL', $cerrar)
    , @('CerrarTodas', 3186, 'POWERSHELL', $cerrar)
    , @('Abrir', 210, 'Programa', $null)
    , @('PonerPowerShell', 51, 'POWERSHELL', '[System64Folder]WindowsPowerShell\v1.0\powershell.exe')
    , @('PonerIconos', 51, 'ICONOS', '[System64Folder]ie4uinit.exe')
    # 242: un programa de Windows, sin esperarlo y seguir aunque falle.
    , @('Iconos', 242, 'ICONOS', '-show')
    , @('Parar', 3154, 'Programa', '--administrador parar-servicio')
    , @('Deshacer', 3410, 'Programa', '--administrador desinstalar')
    , @('Preparar', 3090, 'Programa', '--administrador instalar')
    , @('PrepararConRed', 3090, 'Programa', '--administrador instalar-con-red')
    , @('Quitar', 3154, 'Programa', '--administrador desinstalar')
)

$pasos = @("Action $llave", "Condition $texto", 'Sequence SHORT')
$comunes = @(
    , @('AppSearch', $null, 50)
    , @('LaunchConditions', $null, 100)
    , @('FindRelatedProducts', $null, 200)
    , @('NoVolverAtras', 'MASNUEVA AND NOT Installed', 210)
    , @('CostInitialize', $null, 800)
    , @('FileCost', $null, 900)
    , @('CostFinalize', $null, 1000)
)
Add-Tabla 'LaunchCondition' @("Condition $fijo", 'Description CHAR(255) NOT NULL LOCALIZABLE') 1 @(
    , @('VersionNT64', 'KRONOX necesita Windows de 64 bits.')
)
Add-Tabla 'InstallUISequence' $pasos 1 ($comunes + @(
        , @('ExecuteAction', $null, 1300)
        # Solo con doble clic: por directiva no hay nadie mirando.
        , @('Abrir', 'NOT (REMOVE="ALL")', 1310)
    ))
$pone = 'NOT (REMOVE="ALL")'
$conRed = '(RED = "1" OR (NOT RED AND REDANTES))'
Add-Tabla 'InstallExecuteSequence' $pasos 1 ($comunes + @(
        , @('PonerPowerShell', $null, 1390)
        # Antes de comprobar los archivos, para que Windows no pregunte por ella.
        , @('Cerrar', $null, 1395)
        , @('InstallValidate', $null, 1400)
        , @('InstallInitialize', $null, 1500)
        # Quitar la versión anterior va justo aquí. Windows no admite antes
        # ningún paso que cambie el equipo: si lo hay, da el error 2613.
        , @('RemoveExistingProducts', $null, 1501)
        # La copia que haya se cierra antes de cambiarla. La que se va por una
        # más nueva también pasa por aquí, y no pierde sus ajustes.
        , @('Parar', 'Installed OR CONINNO', 1510)
        # Las de otras personas con la sesión abierta en este equipo.
        , @('CerrarTodas', 'Installed OR ANTERIOR OR CONINNO', 1520)
        , @('Quitar', 'REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE', 1530)
        , @('ProcessComponents', $null, 1600)
        , @('RemoveRegistryValues', $null, 2600)
        , @('RemoveShortcuts', $null, 3200)
        , @('RemoveFiles', $null, 3500)
        , @('InstallFiles', $null, 4000)
        , @('CreateShortcuts', $null, 4500)
        , @('WriteRegistryValues', $null, 5000)
        , @('Deshacer', 'NOT Installed AND NOT ANTERIOR AND NOT CONINNO', 5800)
        , @('Preparar', "$pone AND NOT $conRed", 5810)
        , @('PrepararConRed', "$pone AND $conRed", 5820)
        , @('RegisterUser', $null, 6000)
        , @('RegisterProduct', $null, 6100)
        , @('PublishFeatures', $null, 6300)
        , @('PublishProduct', $null, 6400)
        , @('InstallFinalize', $null, 6600)
        # Que no se vean los iconos de la versión anterior.
        , @('PonerIconos', $pone, 6610)
        , @('Iconos', $pone, 6620)
    ))
# Para sacar los archivos sin instalar: msiexec /a
Add-Tabla 'AdminExecuteSequence' $pasos 1 @(
    , @('CostInitialize', $null, 800)
    , @('FileCost', $null, 900)
    , @('CostFinalize', $null, 1000)
    , @('InstallValidate', $null, 1400)
    , @('InstallInitialize', $null, 1500)
    , @('InstallAdminPackage', $null, 3900)
    , @('InstallFiles', $null, 4000)
    , @('InstallFinalize', $null, 6600)
)
# Asignar por directiva publica el producto antes de instalarlo.
Add-Tabla 'AdvtExecuteSequence' $pasos 1 @(
    , @('CostInitialize', $null, 800)
    , @('CostFinalize', $null, 1000)
    , @('InstallValidate', $null, 1400)
    , @('InstallInitialize', $null, 1500)
    , @('PublishFeatures', $null, 6300)
    , @('PublishProduct', $null, 6400)
    , @('InstallFinalize', $null, 6600)
)

Invoke-Orden 'INSERT INTO `_Streams` (`Name`, `Data`) VALUES (?, ?)' @('programa.cab', "$medio\programa.cab") 2

$resumen = Invoke-Com $base 'SummaryInformation' 'GetProperty' @(20)
$ahora = [DateTime]::Now
foreach ($dato in @(
        , @(1, 1252)
        , @(2, 'Installation Database')
        , @(3, 'KRONOX')
        , @(4, 'KRONOX')
        , @(7, 'x64;3082')
        , @(9, [guid]::NewGuid().ToString('B').ToUpper())
        , @(12, $ahora)
        , @(13, $ahora)
        , @(14, 500)
        , @(15, 2)
        , @(18, 'armar-msi.ps1')
        , @(19, 2)
    )) { Invoke-Com $resumen 'Property' 'SetProperty' $dato | Out-Null }
Invoke-Com $resumen 'Persist' 'InvokeMethod' $null | Out-Null
Invoke-Com $base 'Commit' 'InvokeMethod' $null | Out-Null

# Windows suelta el archivo cuando nadie lo usa.
foreach ($objeto in $resumen, $base, $instalador) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($objeto) }
[GC]::Collect(); [GC]::WaitForPendingFinalizers()
