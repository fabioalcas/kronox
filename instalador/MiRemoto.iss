; Asistente de instalación de KRONOX. Lo arma instalador\armar.ps1 con Inno Setup.
; Pide permiso de administrador una sola vez, al abrirse.

#ifndef Version
  #error Usa instalador\armar.ps1, que pasa la versión y la carpeta del programa.
#endif

[Setup]
AppId={{6E0F3A52-6C0B-4B63-9E55-2B4D0B7A9C31}
AppName=KRONOX
AppVersion={#Version}
AppPublisher=KRONOX
VersionInfoVersion={#Version}
; La carpeta, el programa instalado y el registro de Windows conservan el nombre
; de antes: de ellos dependen el servicio, las actualizaciones y GLPI.
DefaultDirName={autopf}\Mi Remoto
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableWelcomePage=no
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SetupIconFile=..\crates\escritorio\recursos\icono.ico
UninstallDisplayIcon={app}\MiRemoto.exe
UninstallDisplayName=KRONOX
OutputBaseFilename=MiRemoto-Instalador
OutputDir={#Salida}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Si la app está abierta, el asistente la cierra para poder actualizarla.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "icono"; Description: "Poner un acceso directo en el escritorio"
Name: "arranque"; Description: "Abrir KRONOX al iniciar sesión en Windows"
Name: "red"; Description: "Permitir entrar por la dirección de este equipo, desde su red local o Tailscale"; Flags: unchecked; Check: not RedPuesta
; Al actualizar queda como estaba.
Name: "redsigue"; Description: "Permitir entrar por la dirección de este equipo, desde su red local o Tailscale"; Check: RedPuesta

[Files]
; El programa no va aquí dentro, para no llevarlo dos veces: MiRemoto.exe lo deja al lado.
; Al copiarlo se comprueba su huella; si no es exactamente ese, no se instala.
Source: "{src}\MiRemoto-Programa.exe"; DestDir: "{app}"; DestName: "MiRemoto.exe"; ExternalSize: {#Tamano}; Hash: "{#Huella}"; Flags: external ignoreversion
; El propio asistente, para poder llevar esta versión a otro equipo desde una sesión.
Source: "{srcexe}"; DestDir: "{app}"; DestName: "MiRemoto-Instalador.exe"; Flags: external ignoreversion

[InstallDelete]
; Los accesos directos con el nombre de antes de la 0.9.5.
Type: files; Name: "{autoprograms}\Mi Remoto.lnk"
Type: files; Name: "{autodesktop}\Mi Remoto.lnk"

[Icons]
Name: "{autoprograms}\KRONOX"; Filename: "{app}\MiRemoto.exe"
Name: "{autodesktop}\KRONOX"; Filename: "{app}\MiRemoto.exe"; Tasks: icono

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "MiRemoto"; ValueData: """{app}\MiRemoto.exe"" --inicio"; Flags: uninsdeletevalue; Tasks: arranque
; Al reinstalar sin la casilla, deja de arrancar solo.
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "MiRemoto"; Flags: deletevalue; Tasks: not arranque

[Run]
; Registro propio en el Visor de eventos, servicio del modo administrador y reglas del firewall: la de conexión directa siempre, y la de la red local si se eligió.
Filename: "{app}\MiRemoto.exe"; Parameters: "--administrador instalar"; StatusMsg: "Preparando el registro y el firewall..."; Flags: runhidden; Tasks: not red and not redsigue
Filename: "{app}\MiRemoto.exe"; Parameters: "--administrador instalar-con-red"; StatusMsg: "Preparando el registro y el firewall..."; Flags: runhidden; Tasks: red or redsigue
; Que Windows vuelva a leer los iconos y no enseñe los de la versión anterior.
Filename: "{sys}\ie4uinit.exe"; Parameters: "-show"; Flags: runhidden nowait runasoriginaluser
; La app se abre con los permisos normales de la persona, no como administrador.
Filename: "{app}\MiRemoto.exe"; Description: "Abrir KRONOX"; Flags: postinstall nowait skipifsilent runasoriginaluser
; Actualizar desde la app: sin preguntas, y al final vuelve a quedar abierta.
Filename: "{app}\MiRemoto.exe"; Flags: nowait runasoriginaluser; Check: Reabrir

[Code]
const
  { La familia del .msi. Es la misma de armar-msi.ps1. }
  Familia = '{B1B0B5A4-0E0C-4C1B-9F0E-6D1B7C3E52A8}';

function MsiEnumRelatedProducts(Familia: String; Cero, Lugar: Cardinal; Producto: String): Cardinal;
external 'MsiEnumRelatedProductsW@msi.dll stdcall';

function Reabrir(): Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:ABRIR|0}') = '1');
end;

{ ¿Ya se permitía entrar por la red local? }
function RedPuesta(): Boolean;
var
  Programa: String;
begin
  Result := RegQueryStringValue(HKLM64, 'SOFTWARE\MiRemoto', 'Programa', Programa) and (Programa <> '');
end;

{ Si estaba puesto con el .msi, se quita sin perder el número ni los ajustes:
  se le dice que viene otra versión, y entonces solo se lleva sus archivos. }
function QuitarMsi(): Boolean;
var
  Producto: String;
  Codigo, Vueltas: Integer;
begin
  Result := True;
  Vueltas := 0;
  Producto := StringOfChar(' ', 39);
  while Result and (Vueltas < 5) and (MsiEnumRelatedProducts(Familia, 0, 0, Producto) = 0) do
  begin
    Producto := Copy(Producto, 1, 38);
    Result := Exec(ExpandConstant('{sys}\msiexec.exe'), '/x ' + Producto + ' /qn /norestart UPGRADINGPRODUCTCODE=' + Producto, '', SW_HIDE, ewWaitUntilTerminated, Codigo)
      and ((Codigo = 0) or (Codigo = 3010) or (Codigo = 1605));
    Log('Quitar el .msi ' + Producto + ': ' + IntToStr(Codigo));
    Vueltas := Vueltas + 1;
    Producto := StringOfChar(' ', 39);
  end;
end;

{ Antes de cambiar el programa se cierran la app y su servicio. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Codigo: Integer;
begin
  if FileExists(ExpandConstant('{app}\MiRemoto.exe')) then
    Exec(ExpandConstant('{app}\MiRemoto.exe'), '--administrador parar-servicio', '', SW_HIDE, ewWaitUntilTerminated, Codigo);
  if QuitarMsi() then
    Result := ''
  else
    Result := 'No se pudo quitar la versión anterior de KRONOX. Reinicia el equipo y prueba otra vez.';
end;

{ Lo que dejó MiRemoto.exe al lado ya no hace falta. }
procedure DeinitializeSetup();
begin
  DeleteFile(ExpandConstant('{src}\MiRemoto-Programa.exe'));
end;

[UninstallRun]
; Cierra la app y quita su servicio, las reglas del firewall y el acceso desatendido. El registro de conexiones se conserva.
Filename: "{app}\MiRemoto.exe"; Parameters: "--administrador desinstalar"; Flags: runhidden; RunOnceId: "Desinstalar"
