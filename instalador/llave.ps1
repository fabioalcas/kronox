# Copia con contraseña de la llave que firma las actualizaciones, y su vuelta.
#   .\instalador\llave.ps1 respaldar E:\
#   .\instalador\llave.ps1 restaurar E:\kronox-llave.pem
# La contraseña no se muestra ni se guarda. La llave no se escribe sin cifrar.
param(
    [Parameter(Mandatory)][ValidateSet('respaldar', 'restaurar')][string]$Que,
    [Parameter(Mandatory)][string]$Donde
)
$ErrorActionPreference = 'Stop'

function Read-Clave([string]$Pregunta) {
    (New-Object Net.NetworkCredential '', (Read-Host $Pregunta -AsSecureString)).Password
}

$openssl = "$env:ProgramFiles\Git\usr\bin\openssl.exe"
if (-not (Test-Path $openssl)) { throw 'Falta OpenSSL, que viene con Git para Windows.' }
if (-not (Test-Path $Donde)) { throw "No encuentro $Donde. ¿Está puesta la memoria?" }

if ($Que -eq 'respaldar') {
    $archivo = Join-Path (Resolve-Path $Donde).Path 'kronox-llave.pem'
    $clave = Read-Clave 'Contraseña nueva para la copia (16 letras o más)'
    if ($clave.Length -lt 16) { throw 'Muy corta. Usa 16 letras o más, por ejemplo cinco palabras al azar.' }
    if ($clave -cne (Read-Clave 'Escríbela otra vez')) { throw 'No son iguales. No se hizo nada.' }
} else {
    $archivo = (Resolve-Path $Donde).Path
    $clave = Read-Clave 'Contraseña de la copia'
}

$env:KRONOX_CLAVE = $clave
$env:KRONOX_OPENSSL = $openssl
Push-Location "$PSScriptRoot\.."
try {
    cargo run --quiet --locked -p escritorio --example firmar -- $Que $archivo
    if ($LASTEXITCODE) { throw 'No se pudo. Lee el mensaje de arriba.' }
} finally {
    Pop-Location
    Remove-Item env:KRONOX_CLAVE, env:KRONOX_OPENSSL
}
