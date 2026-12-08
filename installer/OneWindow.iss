; One window for the whole setup and uninstall, the same in all HeMi installers (included at the end of <App>.iss):
; - "Only for me / For all users" is a page of the wizard, not the small dialog of Inno Setup. For all users Setup starts
;   again with /ALLUSERS (Windows asks for administrator rights) and this one waits for it, then closes.
; - Uninstall without the yes / no question of Windows: the uninstaller starts again with /SILENT /ASK, its first page
;   asks whether to delete the settings too, then the same window shows the progress. A quiet uninstall keeps them.
; Needs before the include:  #define SettingsDir "{userappdata}\HeMi\<App>"
; The script of the app asks DeleteWanted in CurUninstallStepChanged (True: delete the settings).

#define OneWindowApp SetupSetting("AppName")
#define OneWindowKey SetupSetting("AppId") + "_is1"

[CustomMessages]
en.ModeTitle=Installation for
en.ModeDesc=Who will use {#OneWindowApp} on this computer?
en.ModeSub=Each user keeps their own settings in either case.
en.ModeMe=Only for me (recommended, no administrator needed)
en.ModeAll=For all users of this computer (needs administrator)
en.ModeNoAdmin=Setup could not be started as administrator. Choose "Only for me" or try again.
en.UninstallTitle=Uninstall {#OneWindowApp}
en.UninstallText={#OneWindowApp} will be removed from this computer.
en.DeleteSettings=Also delete the settings of {#OneWindowApp}
en.DeleteSettingsHint=Keep them to use them again when you install {#OneWindowApp} later.
en.UninstallButton=Uninstall
cs.ModeTitle=Instalace pro
cs.ModeDesc=Kdo bude {#OneWindowApp} na tomto počítači používat?
cs.ModeSub=Každý uživatel má v obou případech své vlastní nastavení.
cs.ModeMe=Jen pro mě (doporučeno, bez oprávnění správce)
cs.ModeAll=Pro všechny uživatele počítače (vyžaduje oprávnění správce)
cs.ModeNoAdmin=Instalaci se nepodařilo spustit jako správce. Zvolte „Jen pro mě“ nebo to zkuste znovu.
cs.UninstallTitle=Odinstalovat {#OneWindowApp}
cs.UninstallText={#OneWindowApp} bude odebrán z tohoto počítače.
cs.DeleteSettings=Smazat i nastavení aplikace {#OneWindowApp}
cs.DeleteSettingsHint=Když ho ponecháte, použije se znovu při pozdější instalaci.
cs.UninstallButton=Odinstalovat

[Code]
var
  ModePage: TInputOptionWizardPage;
  { the copy for all users took over: this one closes quietly }
  Relaunched: Boolean;
  DeleteCheck: TNewCheckBox;

function CmdHas(const Name: String): Boolean;
begin
  Result := Pos(Uppercase(Name), Uppercase(GetCmdTail)) > 0;
end;

<event('InitializeWizard')>
procedure OneWindowWizard;
begin
  ModePage := CreateInputOptionPage(wpWelcome, CustomMessage('ModeTitle'), CustomMessage('ModeDesc'),
    CustomMessage('ModeSub'), True, False);
  ModePage.Add(CustomMessage('ModeMe'));
  ModePage.Add(CustomMessage('ModeAll'));
  { preselected: where it is installed now }
  if RegKeyExists(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#OneWindowKey}') then
    ModePage.SelectedValueIndex := 1
  else
    ModePage.SelectedValueIndex := 0;
end;

{ chosen already: the copy for all users, or /CURRENTUSER or /ALLUSERS on the command line (HeMi Launcher, updates) }
<event('ShouldSkipPage')>
function OneWindowSkip(PageID: Integer): Boolean;
begin
  Result := (ModePage <> nil) and (PageID = ModePage.ID)
    and (IsAdminInstallMode or CmdHas('/CURRENTUSER') or CmdHas('/ALLUSERS'));
end;

<event('NextButtonClick')>
function OneWindowNext(CurPageID: Integer): Boolean;
var
  Code: Integer;
  Params: String;
begin
  Result := True;
  if (ModePage = nil) or (CurPageID <> ModePage.ID) or IsAdminInstallMode then Exit;
  if ModePage.SelectedValueIndex <> 1 then Exit;
  Result := False;
  Params := '/ALLUSERS /LANG=' + ActiveLanguage;
  if CmdHas('/LAUNCHER') then Params := Params + ' /LAUNCHER';
  { Setup asks for administrator (UAC) itself when started with /ALLUSERS. Inno does not start its own exe from the
    script, so cmd starts it, and waits: whoever started this Setup (HeMi Launcher) waits for the installation too. }
  WizardForm.Hide;
  if Exec(ExpandConstant('{cmd}'), '/c start "" /wait "' + ExpandConstant('{srcexe}') + '" ' + Params,
    '', SW_HIDE, ewWaitUntilTerminated, Code) and ((Code = 0) or (Code = 2) or (Code = 5)) then
  begin
    { 0 installed, 2 / 5 cancelled in that window: nothing more to do here }
    Relaunched := True;
    WizardForm.Close;
  end
  else
  begin
    WizardForm.Show;
    Log(Format('cannot start %s /ALLUSERS: %d', [ExpandConstant('{srcexe}'), Code]));
    if Code <> 1223 then { 1223: the question of Windows was cancelled }
      MsgBox(CustomMessage('ModeNoAdmin') + #13#10#13#10 + SysErrorMessage(Code), mbError, MB_OK);
  end;
end;

<event('CancelButtonClick')>
procedure OneWindowCancel(CurPageID: Integer; var Cancel, Confirm: Boolean);
begin
  if Relaunched then Confirm := False;
end;

{ uninstall }

function UninstallAsked: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/ASK') = 0 then Result := True;
end;

function GetCurrentProcessId: Cardinal; external 'GetCurrentProcessId@kernel32.dll stdcall';

{ started by hand (Settings of Windows, the Start menu, HeMi Launcher): again with the question in the window. The new
  one starts only after this one has ended: this one holds unins000.dat (a new one started at once could not open it,
  error 32 – tested). HeMi Launcher waits while unins000.exe runs. }
<event('InitializeUninstall')>
function OneWindowUninstall: Boolean;
var
  Code: Integer;
  Exe: String;
begin
  Result := True;
  if UninstallSilent then Exit;
  Result := False;
  Exe := ExpandConstant('{uninstallexe}');
  StringChangeEx(Exe, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -WindowStyle Hidden -Command "Wait-Process -Id ' + IntToStr(GetCurrentProcessId) +
    ' -ErrorAction SilentlyContinue; Start-Process -FilePath ''' + Exe + ''' -ArgumentList ''/SILENT'',''/ASK''"',
    '', SW_HIDE, ewNoWait, Code);
end;

<event('InitializeUninstallProgressForm')>
procedure OneWindowUninstallForm;
var
  Page: TNewNotebookPage;
  Text, Hint: TNewStaticText;
  Next, Cancel: TNewButton;
begin
  if not UninstallAsked then Exit;
  Page := TNewNotebookPage.Create(UninstallProgressForm);
  Page.Notebook := UninstallProgressForm.InnerNotebook;
  Page.Parent := UninstallProgressForm.InnerNotebook;
  Page.Align := alClient;

  Text := TNewStaticText.Create(UninstallProgressForm);
  Text.Parent := Page;
  Text.Top := UninstallProgressForm.StatusLabel.Top;
  Text.Left := UninstallProgressForm.StatusLabel.Left;
  Text.Width := UninstallProgressForm.StatusLabel.Width;
  Text.AutoSize := False;
  Text.WordWrap := True;
  Text.Height := ScaleY(40);
  Text.Caption := CustomMessage('UninstallText');

  { the settings: only when there are any }
  if DirExists(ExpandConstant('{#SettingsDir}')) then
  begin
    DeleteCheck := TNewCheckBox.Create(UninstallProgressForm);
    DeleteCheck.Parent := Page;
    DeleteCheck.Top := Text.Top + Text.Height + ScaleY(12);
    DeleteCheck.Left := Text.Left;
    DeleteCheck.Width := Text.Width;
    DeleteCheck.Height := ScaleY(20);
    DeleteCheck.Caption := CustomMessage('DeleteSettings');
    DeleteCheck.Checked := False;

    Hint := TNewStaticText.Create(UninstallProgressForm);
    Hint.Parent := Page;
    Hint.Top := DeleteCheck.Top + DeleteCheck.Height + ScaleY(4);
    Hint.Left := Text.Left + ScaleX(18);
    Hint.Width := Text.Width - ScaleX(18);
    Hint.AutoSize := False;
    Hint.WordWrap := True;
    Hint.Height := ScaleY(32);
    Hint.Caption := CustomMessage('DeleteSettingsHint');
  end;

  UninstallProgressForm.InnerNotebook.ActivePage := Page;
  UninstallProgressForm.PageNameLabel.Caption := CustomMessage('UninstallTitle');
  UninstallProgressForm.PageDescriptionLabel.Caption := '';

  Cancel := UninstallProgressForm.CancelButton;
  Next := TNewButton.Create(UninstallProgressForm);
  Next.Parent := UninstallProgressForm;
  Next.Width := Cancel.Width;
  Next.Height := Cancel.Height;
  Next.Top := Cancel.Top;
  Next.Left := Cancel.Left - Next.Width - ScaleX(10);
  Next.Caption := CustomMessage('UninstallButton');
  Next.ModalResult := mrOk;
  Next.Default := True;
  Cancel.Enabled := True;
  Cancel.ModalResult := mrCancel;

  if UninstallProgressForm.ShowModal = mrCancel then Abort;

  { back to the progress page }
  UninstallProgressForm.InnerNotebook.ActivePage := UninstallProgressForm.InstallingPage;
  UninstallProgressForm.PageNameLabel.Caption := SetupMessage(msgWizardUninstalling);
  Next.Visible := False;
  Cancel.Enabled := False;
end;

{ the settings go only when asked for: the check box (a quiet uninstall keeps them) }
function DeleteWanted: Boolean;
begin
  Result := (DeleteCheck <> nil) and DeleteCheck.Checked;
end;
