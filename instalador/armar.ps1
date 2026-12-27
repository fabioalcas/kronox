# Arma los tres archivos del Release en target\entregables:
#   MiRemoto-Instalador.exe  asistente de instalación
#   MiRemoto.exe             sin instalar, con el instalador pegado al final
#   MiRemoto-Soporte.exe     Soporte rápido
# Antes hay que compilar: cargo build --locked --release
# Con -Salida los deja en otra carpeta, por si los de antes están abiertos.
param(
    [string]$Compilado = "$PSScriptRoot\..\target\release",
    [string]$Salida = "$PSScriptRoot\..\target\entregables"
)
$ErrorActionPreference = 'Stop'

$raiz = (Resolve-Path "$PSScriptRoot\..").Path
$compilado = (Resolve-Path $Compilado).Path
$salida = (New-Item -ItemType Directory -Force $Salida).FullName

$cargo = [IO.File]::ReadAllText("$raiz\Cargo.toml")
if ($cargo -notmatch '(?m)^version = "([0-9.]+)"') { throw 'No encuentro la versión en Cargo.toml' }
$version = $Matches[1]
if ((Get-Item "$compilado\MiRemoto.exe").VersionInfo.ProductVersion -notlike "$version*") {
    throw "MiRemoto.exe no es de la versión $version. Compila otra vez."
}

$inno = @("${env:ProgramFiles(x86)}", $env:ProgramFiles, "$env:LOCALAPPDATA\Programs") |
    ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $inno) { throw 'Falta Inno Setup 6' }
& $inno /Q "/DVersion=$version" "/DPrograma=$compilado\MiRemoto.exe" "/DSalida=$salida" "$PSScriptRoot\MiRemoto.iss"
if ($LASTEXITCODE) { throw 'Inno Setup no pudo armar el asistente' }

# El final que lee crates\escritorio\src\instalar.rs: instalador, largo y marca.
$programa = [IO.File]::ReadAllBytes("$compilado\MiRemoto.exe")
$asistente = [IO.File]::ReadAllBytes("$salida\MiRemoto-Instalador.exe")
$archivo = [IO.File]::Create("$salida\MiRemoto.exe")
try {
    $marca = [Text.Encoding]::ASCII.GetBytes("MIREMOTO-INST-1`0")
    foreach ($parte in $programa, $asistente, [BitConverter]::GetBytes([uint64]$asistente.Length), $marca) {
        $archivo.Write($parte, 0, $parte.Length)
    }
} finally { $archivo.Dispose() }
Copy-Item "$compilado\MiRemotoSoporte.exe" "$salida\MiRemoto-Soporte.exe" -Force
Get-ChildItem $salida -Filter *.exe | ForEach-Object {
    '{0}  {1:N1} MB  {2}' -f $_.Name, ($_.Length / 1MB), (Get-FileHash $_.FullName).Hash
}
