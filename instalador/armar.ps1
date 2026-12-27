# Arma target\entregables\MiRemoto.exe: el programa con el instalador pegado
# al final. El instalador no repite el programa: solo sabe su huella. Sin instalar da soporte; con su botón Instalar se queda con todo.
# Antes hay que compilar: cargo build --locked --release
# Con -Salida lo deja en otra carpeta, por si el de antes está abierto.
param(
    [string]$Compilado = "$PSScriptRoot\..\target\release",
    [string]$Salida = "$PSScriptRoot\..\target\entregables"
)
$ErrorActionPreference = 'Stop'

$raiz = (Resolve-Path "$PSScriptRoot\..").Path
$compilado = (Resolve-Path $Compilado).Path
$salida = (New-Item -ItemType Directory -Force $Salida).FullName
$medio = (New-Item -ItemType Directory -Force "$raiz\target\instalador").FullName

$cargo = [IO.File]::ReadAllText("$raiz\Cargo.toml")
if ($cargo -notmatch '(?m)^version = "([0-9.]+)"') { throw 'No encuentro la versión en Cargo.toml' }
$version = $Matches[1]
if ((Get-Item "$compilado\MiRemoto.exe").VersionInfo.ProductVersion -notlike "$version*") {
    throw "MiRemoto.exe no es de la versión $version. Compila otra vez."
}

$inno = @("${env:ProgramFiles(x86)}", $env:ProgramFiles, "$env:LOCALAPPDATA\Programs") |
    ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $inno) { throw 'Falta Inno Setup 6' }
$huella = (Get-FileHash "$compilado\MiRemoto.exe" -Algorithm SHA256).Hash.ToLower()
$tamano = (Get-Item "$compilado\MiRemoto.exe").Length
& $inno /Q "/DVersion=$version" "/DHuella=$huella" "/DTamano=$tamano" "/DSalida=$medio" "$PSScriptRoot\MiRemoto.iss"
if ($LASTEXITCODE) { throw 'Inno Setup no pudo armar el asistente' }

# El final que lee crates\escritorio\src\instalar.rs: instalador, largo y marca.
$programa = [IO.File]::ReadAllBytes("$compilado\MiRemoto.exe")
$asistente = [IO.File]::ReadAllBytes("$medio\MiRemoto-Instalador.exe")
$archivo = [IO.File]::Create("$salida\MiRemoto.exe")
try {
    $marca = [Text.Encoding]::ASCII.GetBytes("MIREMOTO-INST-1`0")
    foreach ($parte in $programa, $asistente, [BitConverter]::GetBytes([uint64]$asistente.Length), $marca) {
        $archivo.Write($parte, 0, $parte.Length)
    }
} finally { $archivo.Dispose() }

& "$PSScriptRoot\armar-msi.ps1" -Programa "$compilado\MiRemoto.exe" -Version $version -Destino "$salida\MiRemoto.msi"

Get-Item "$salida\MiRemoto.exe", "$salida\MiRemoto.msi" | ForEach-Object {
    '{0}  {1:N1} MB  {2}' -f $_.Name, ($_.Length / 1MB), (Get-FileHash $_.FullName).Hash
}
