; Installer hooks for AMD Liquid HUD.
;
; Three jobs, all of them about not leaving anything behind.
;
; 1. Installing over a per-user build. Everything up to 3.1.0 installed into
;    %LOCALAPPDATA% and registered itself under the current user; this build
;    installs per machine into Program Files and registers itself under the
;    machine. Windows would happily keep both entries in Apps and Features and
;    leave the old logon task pointing at the old folder, so the old install is
;    removed first. Its settings are left alone: the look and the per-game
;    profiles live in the app data folder, which the old uninstaller only
;    deletes when it is asked to.
;
;    The folder to remove is built from %LOCALAPPDATA% and the product name, and
;    never read from the registry. This hook runs elevated, and an uninstall path
;    read from HKCU is a path any program running as the user can choose, so it
;    would decide which folder an administrator deletes. The registry entry is
;    still removed, but only after the folder has been, and nothing in it is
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
; Files, and so does the uninstaller.

!define HUD_TASK "AMD Liquid HUD"
!define HUD_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
; The folder the app itself writes to, under %LOCALAPPDATA%. Kept here rather
; than derived from the bundle id because it is not the bundle id folder.
!define HUD_DATA_FOLDER "AMDLiquidHUD"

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
    ${If} ${FileExists} "$R0\*.*"
      RMDir /r "$R0"
    ${EndIf}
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
  ; program, and a task deleted a moment too late is a task left behind.
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'

  ; An earlier per-user installation, if there is one. Its uninstaller is run
  ; only when the file is actually there; the folder is then removed either way,
  ; because a half-finished install can leave one without the other.
  DetailPrint "Checking for an earlier per-user installation..."
  StrLen $R1 "$LOCALAPPDATA"
  ${If} $R1 > 3
    StrCpy $R0 "$LOCALAPPDATA\${PRODUCTNAME}"
    ${If} ${FileExists} "$R0\uninstall.exe"
      DetailPrint "Removing the earlier per-user installation..."
      ExecWait '"$R0\uninstall.exe" /S'
      ; That uninstaller starts a copy of itself and exits, so wait for the
      ; folder to go quiet before deleting what it left behind.
      StrCpy $R3 0
      hud_wait_for_uninstaller:
        ${IfNot} ${FileExists} "$R0\uninstall.exe"
          Goto hud_uninstaller_finished
        ${EndIf}
        Sleep 300
        IntOp $R3 $R3 + 1
        ${If} $R3 < 20
          Goto hud_wait_for_uninstaller
        ${EndIf}
      hud_uninstaller_finished:
    ${EndIf}
  ${EndIf}

  DetailPrint "Removing the earlier per-user folder..."
  !insertmacro HUD_REMOVE_LOCAL_FOLDER "${PRODUCTNAME}" hud_skip_old_folder

  ; The entry goes whether or not the folder was there: a build that registered
  ; and then failed to copy would leave the entry on its own.
  DeleteRegKey HKCU "${HUD_UNINSTKEY}"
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
