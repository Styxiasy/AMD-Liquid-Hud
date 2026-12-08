; Installer hooks for AMD Liquid HUD.
;
; Two jobs, both of them about not leaving anything behind.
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
; 2. Uninstalling. The NSIS uninstaller removes the program, the shortcuts and
;    its own entry, and it offers to delete the app data. It cannot know about
;    the "start with Windows" Scheduled Task, because the app creates that
;    itself, so the hook deletes it. Both hooks run elevated: the installer
;    needs administrator rights for Program Files, and so does the uninstaller.

!define HUD_TASK "AMD Liquid HUD"
!define HUD_UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"

!macro NSIS_HOOK_PREINSTALL
  ; The task first: it may be running, and it must not be left pointing at a
  ; folder that is about to disappear.
  DetailPrint "Removing the start-with-Windows task of any earlier build..."
  ; Waited on, not fired and forgotten: the install goes on to replace the
  ; program, and a task deleted a moment too late is a task left behind.
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'

  ReadRegStr $0 HKCU "${HUD_UNINSTKEY}" "UninstallString"
  ${If} $0 != ""
    DetailPrint "Removing the earlier per-user installation..."
    ; The value is the uninstaller path in quotes: "C:\...\uninstall.exe"
    StrCpy $0 $0 -1 1
    ${GetParent} $0 $1
    ExecWait '"$0" /S'
    RMDir /r "$1"
    DeleteRegKey HKCU "${HUD_UNINSTKEY}"
  ${EndIf}

  ; A leftover folder with no entry to match, from a build that failed to
  ; register, still has to go.
  ${If} ${FileExists} "$LOCALAPPDATA\${PRODUCTNAME}\*.*"
    DetailPrint "Removing the earlier per-user folder..."
    RMDir /r "$LOCALAPPDATA\${PRODUCTNAME}"
  ${EndIf}
  DeleteRegKey HKCU "${HUD_UNINSTKEY}"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing the start-with-Windows task..."
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
