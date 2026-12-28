; Instalador do SharkMediaPlayer (Inno Setup 6), gerado por ferramentas\empacotar.ps1.
;
; Instala só para o usuário atual, sem pedir administrador. O Windows App Runtime vai junto.

#ifndef Versao
  #error Defina a versão: /DVersao=1.2.3
#endif
#ifndef Pacotes
  #error Defina a pasta dos pacotes: /DPacotes=C:\...\target\pacotes
#endif

[Setup]
AppId={{588F1218-A672-4C44-B5A3-EC24F1CB9A67}
AppName=SharkMediaPlayer
AppVersion={#Versao}
AppPublisher=SharkSource
AppPublisherURL=https://github.com/SharkSource/SharkMediaPlayer
AppSupportURL=https://github.com/SharkSource/SharkMediaPlayer/issues
VersionInfoVersion={#Versao}
DefaultDirName={localappdata}\Programs\SharkMediaPlayer
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
OutputDir={#Pacotes}
OutputBaseFilename=sharkmediaplayer-{#Versao}-instalador
SetupIconFile=..\assets\sharkmediaplayer.ico
UninstallDisplayIcon={app}\SharkMediaPlayer.exe
UninstallDisplayName=SharkMediaPlayer
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "area"; Description: "Criar um atalho na área de trabalho"; Flags: unchecked

[InstallDelete]
; O Windows App Runtime da versão anterior pode ter outros arquivos.
Type: files; Name: "{app}\*.dll"
Type: files; Name: "{app}\*.pri"
; Até a 0.1.1, o atalho ficava fora da pasta SharkApps.
Type: files; Name: "{userprograms}\SharkMediaPlayer.lnk"

[Files]
Source: "{#Pacotes}\x64\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\SharkApps\SharkMediaPlayer"; Filename: "{app}\SharkMediaPlayer.exe"
Name: "{userdesktop}\SharkMediaPlayer"; Filename: "{app}\SharkMediaPlayer.exe"; Tasks: area

; Fica quando ainda há outro app nela.
[UninstallDelete]
Type: dirifempty; Name: "{userprograms}\SharkApps"

[Run]
Filename: "{app}\SharkMediaPlayer.exe"; Description: "Abrir o SharkMediaPlayer"; Flags: nowait postinstall skipifsilent

[Code]
{ Primeiro pede para fechar; só depois força. }
procedure EncerrarPrograma;
var
  Codigo, Vez: Integer;
begin
  for Vez := 1 to 8 do
  begin
    if not Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM SharkMediaPlayer.exe', '', SW_HIDE, ewWaitUntilTerminated, Codigo) or (Codigo <> 0) then
      Exit;
    Sleep(500);
  end;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM SharkMediaPlayer.exe', '', SW_HIDE, ewWaitUntilTerminated, Codigo);
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  EncerrarPrograma;
end;

procedure CurUninstallStepChanged(Etapa: TUninstallStep);
var
  Dados: String;
begin
  if Etapa = usUninstall then
    EncerrarPrograma;
  if Etapa = usPostUninstall then
  begin
    Dados := ExpandConstant('{localappdata}\SharkMediaPlayer');
    if DirExists(Dados) and (SuppressibleMsgBox('Apagar também as listas, as configurações e as capas guardadas do SharkMediaPlayer? As suas músicas e os seus vídeos não são tocados.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
      DelTree(Dados, True, True, True);
  end;
end;
