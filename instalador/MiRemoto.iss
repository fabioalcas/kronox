; Asistente de instalación de Mi Remoto. Lo arma instalador\armar.ps1 con Inno Setup.
; Pide permiso de administrador una sola vez, al abrirse.

#ifndef Version
  #error Usa instalador\armar.ps1, que pasa la versión y la carpeta del programa.
#endif

[Setup]
AppId={{6E0F3A52-6C0B-4B63-9E55-2B4D0B7A9C31}
AppName=Mi Remoto
AppVersion={#Version}
AppPublisher=Mi Remoto
VersionInfoVersion={#Version}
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
UninstallDisplayName=Mi Remoto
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
Name: "arranque"; Description: "Abrir Mi Remoto al iniciar sesión en Windows"
Name: "red"; Description: "Permitir entrar por la dirección de este equipo, desde su red local o Tailscale"; Flags: unchecked

[Files]
; El programa no va aquí dentro, para no llevarlo dos veces: MiRemoto.exe lo deja al lado.
; Al copiarlo se comprueba su huella; si no es exactamente ese, no se instala.
Source: "{src}\MiRemoto-Programa.exe"; DestDir: "{app}"; DestName: "MiRemoto.exe"; ExternalSize: {#Tamano}; Hash: "{#Huella}"; Flags: external ignoreversion

[Icons]
Name: "{autoprograms}\Mi Remoto"; Filename: "{app}\MiRemoto.exe"
Name: "{autodesktop}\Mi Remoto"; Filename: "{app}\MiRemoto.exe"; Tasks: icono

[Registry]
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "MiRemoto"; ValueData: """{app}\MiRemoto.exe"" --inicio"; Flags: uninsdeletevalue; Tasks: arranque
; Al reinstalar sin la casilla, deja de arrancar solo.
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "MiRemoto"; Flags: deletevalue; Tasks: not arranque

[Run]
; Registro propio en el Visor de eventos, servicio del modo administrador y, si se eligió, la regla del firewall.
Filename: "{app}\MiRemoto.exe"; Parameters: "--administrador instalar"; StatusMsg: "Preparando el registro de conexiones..."; Flags: runhidden; Tasks: not red
Filename: "{app}\MiRemoto.exe"; Parameters: "--administrador instalar-con-red"; StatusMsg: "Preparando el registro y el firewall..."; Flags: runhidden; Tasks: red
; La app se abre con los permisos normales de la persona, no como administrador.
Filename: "{app}\MiRemoto.exe"; Description: "Abrir Mi Remoto"; Flags: postinstall nowait skipifsilent runasoriginaluser

[Code]
{ Con el .msi de la empresa puesto, los cambios llegan por ahí. }
function InitializeSetup(): Boolean;
begin
  Result := not RegValueExists(HKLM64, 'SOFTWARE\MiRemoto', 'Msi');
  if not Result then
    SuppressibleMsgBox('Mi Remoto ya está instalado en este equipo con el paquete .msi. Para cambiar de versión, usa el .msi nuevo.', mbInformation, MB_OK, IDOK);
end;

{ Antes de cambiar el programa se cierran la app y su servicio. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Codigo: Integer;
begin
  if FileExists(ExpandConstant('{app}\MiRemoto.exe')) then
    Exec(ExpandConstant('{app}\MiRemoto.exe'), '--administrador parar-servicio', '', SW_HIDE, ewWaitUntilTerminated, Codigo);
  Result := '';
end;

{ Lo que dejó MiRemoto.exe al lado ya no hace falta. }
procedure DeinitializeSetup();
begin
  DeleteFile(ExpandConstant('{src}\MiRemoto-Programa.exe'));
end;

[UninstallRun]
; Cierra la app y quita su servicio, la regla del firewall y el acceso desatendido. El registro de conexiones se conserva.
Filename: "{app}\MiRemoto.exe"; Parameters: "--administrador desinstalar"; Flags: runhidden; RunOnceId: "Desinstalar"
