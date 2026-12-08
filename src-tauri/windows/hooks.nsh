; Installer hooks for AMD Liquid HUD.
;
; Three jobs, all of them about not leaving anything behind and none of them
; about running anything that the user could have replaced.
;
; 1. Installing over a per-user build. Everything up to 3.1.0 installed into
;    %LOCALAPPDATA% and registered itself under the current user; this build
;    installs per machine into Program Files and registers itself under the
;    machine. Windows would happily keep both entries in Apps and Features and
;    leave the old logon task pointing at the old folder, so the old install is
;    removed first. Its settings are left alone: the look and the per-game
;    profiles live in the app data folder, which the old uninstaller only
;    deleted when it was asked to.
;
;    That old build's uninstaller is never run. It sits in a folder any process
;    running as the user can write to, and this hook runs as administrator, so
;    running it would hand the account to whoever had replaced that file. Its
;    work is short and is done here instead: the folder, the shortcuts, the
;    Apps and Features entry, the app's own registry key and the Run value.
;
;    The folder to remove is built from %LOCALAPPDATA% and the product name, and
;    never read from the registry. An uninstall path read from HKCU is a path any
;    program running as the user can choose, so it would decide which folder an
;    administrator deletes. The registry entry is removed, but nothing in it is
;    used as a path.
;
; 2. Uninstalling. The NSIS uninstaller removes the program, the shortcuts and
;    its own entry, and it offers to delete the app data. It cannot know about
;    the "start with Windows" Scheduled Task, because the app creates that
;    itself, so the hook deletes it. It also does not know about the app's own
;    folder, %LOCALAPPDATA%\AMDLiquidHUD, where the readings log, the CPU
;    temperature log and the CSV log are written: the installer only knows its
;    bundle id folder. So when the user asks for the data to be deleted, that
;    folder goes too, or "delete your data" would mean the webview's data and
;    not the files the app actually wrote.
;
; Both hooks run elevated: the installer needs administrator rights for Program
; Files, and so does the uninstaller. Every program either of them starts is in
; the Windows system folder, by full path, and nothing else is started at all.

!define HUD_TASK "AMD Liquid HUD"
!define HUD_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
; The folder the app itself writes to, under %LOCALAPPDATA%. Kept here rather
; than derived from the bundle id because it is not the bundle id folder.
!define HUD_DATA_FOLDER "AMDLiquidHUD"
; Where the app keeps its own settings key: Software\<publisher>\<product>,
; and the publisher is the product name when the bundle names none.
!define HUD_APPKEY "Software\${PRODUCTNAME}"

; Deletes "$LOCALAPPDATA\<name>", and nothing else. The path is built here from
; a literal, so there is nothing to resolve; the checks below are for the case
; where the environment says something unexpected, and they abort instead of
; deleting whatever the path turned out to be.
!macro HUD_REMOVE_LOCAL_FOLDER name label
  StrLen $R1 "$LOCALAPPDATA"
  ${If} $R1 > 3
    StrCpy $R0 "$LOCALAPPDATA\${name}"
    StrLen $R1 "${name}"
    IntOp $R1 $R1 + 1
    StrCpy $R2 "$R0" $R1 -$R1
    StrCmp $R2 "\${name}" 0 ${label}
    ; Contents, then the folder itself, then a second try. Windows can hold a
    ; handle on a folder for a moment after the last file in it closes, and a
    ; single RMDir then leaves the empty folder behind: the last build of this
    ; hook removed the files and left the folder, and the proof caught it.
    ${If} ${FileExists} "$R0\*.*"
      RMDir /r "$R0"
    ${EndIf}
    ${If} ${FileExists} "$R0\*.*"
      Sleep 1000
      RMDir /r "$R0"
    ${EndIf}
    RMDir "$R0"
  ${Else}
    DetailPrint "No per-user app data folder to clean."
  ${EndIf}
  ${label}:
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; The task first: it may be running, and it must not be left pointing at a
  ; folder that is about to disappear.
  DetailPrint "Removing the start-with-Windows task of any earlier build..."
  ; Waited on, not fired and forgotten: the install goes on to replace the
  ; program, and a task deleted a moment too late is a task left behind. The
  ; program is named by its full path in the system folder, never by bare name.
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'

  ; An earlier per-user installation, if there is one. Every path below is a
  ; per-user one, and this build never changes the shell folder context, so it
  ; is already the current user's; it is set here anyway because that is what
  ; these paths mean.
  SetShellVarContext current

  ; The old program may still be running from the folder below, and a folder
  ; with a running exe in it cannot be removed. This asks Windows to close it
  ; the way the installer already does for this build's own folder. Only when
  ; there is something there: on a machine with no earlier install there is
  ; nothing to close and nothing to ask about.
  ${If} ${FileExists} "$LOCALAPPDATA\${PRODUCTNAME}\${MAINBINARYNAME}.exe"
    DetailPrint "Closing any running copy of the earlier per-user build..."
    !insertmacro CheckIfAppIsRunning "$LOCALAPPDATA\${PRODUCTNAME}\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${EndIf}

  DetailPrint "Removing the earlier per-user folder..."
  !insertmacro HUD_REMOVE_LOCAL_FOLDER "${PRODUCTNAME}" hud_skip_old_folder

  ; The shortcuts that build made, in the places the uninstaller looks for them.
  DetailPrint "Removing the shortcuts of the earlier per-user build..."
  Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  Delete "$SMPROGRAMS\${PRODUCTNAME}\${PRODUCTNAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCTNAME}"
  Delete "$DESKTOP\${PRODUCTNAME}.lnk"

  ; And its registry entries: the Apps and Features entry, the key that holds
  ; its install location, and any Run value it may have written.
  DetailPrint "Removing the registry entries of the earlier per-user build..."
  DeleteRegKey HKCU "${HUD_UNINSTKEY}"
  DeleteRegKey HKCU "${HUD_APPKEY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"

  !if "${INSTALLMODE}" == "both"
    ${If} $MultiUser.InstallMode == "AllUsers"
      SetShellVarContext all
    ${EndIf}
  !endif
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing the start-with-Windows task..."
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; The installer deletes its bundle id folder above this hook. The app's own
  ; folder is not that folder, so it is deleted here, under the same condition:
  ; the user asked for the data to go, and this is an uninstall rather than an
  ; update.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    DetailPrint "Removing the readings and log folder..."
    !insertmacro HUD_REMOVE_LOCAL_FOLDER "${HUD_DATA_FOLDER}" hud_skip_data_folder
  ${EndIf}
!macroend
