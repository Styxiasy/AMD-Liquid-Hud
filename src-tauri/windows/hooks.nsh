; Installer hooks for Liquid HUD.
;
; The rule for this file: the installer and the uninstaller run as
; administrator, so they touch only what they own. That is the program folder in
; Program Files, the shortcuts they create, their own registry keys and the
; "start with Windows" Scheduled Task. They delete nothing in a folder a process
; running as the user can write to, and they start no program that is not in the
; Windows system folder.
;
; Earlier builds tried to be tidier than that: this hook removed the folder of a
; per-user 3.1.0 install, its shortcuts and registry entries, and the uninstaller
; deleted the readings and log folder on request. Each of those was a recursive
; delete, run with administrator rights, over a tree the user can modify while it
; runs. Checking the path and then walking it are two separate operations, so a
; junction swapped in between sends the delete somewhere else. 3.1.2 narrowed
; that. 3.1.3 removes it: there is no elevated delete of user data left.
;
; The uninstaller's "delete app data" check box is hidden for the same reason,
; and a line of text says where the data is. That needed one change to Tauri's
; own installer template, so windows/installer.nsi is a copy of the 2.13.0
; template with that one block changed. A newer Tauri template has to be
; compared against it by hand when the CLI is upgraded.
;
; Consequences, stated so nobody is surprised by them:
;  - Installing over a per-user 3.1.0 copy leaves that copy where it is. Its
;    folder, shortcuts and Apps and Features entry stay until the user removes
;    them. Its old uninstaller is never run by this installer.
;  - Uninstalling leaves the user's settings and logs where they are, whether or
;    not the "delete the application data" box is ticked. The template's own
;    recursive delete of those folders is switched off in the uninstall hook.
;
; The one thing both hooks do run is the Windows scheduler tool, by full path,
; to delete the task this app registers for itself. A task is not a file in a
; user's folder, and an old task would otherwise keep starting a program from
; the old folder at sign-in, elevated.

!define HUD_TASK "Liquid HUD"
; The task name used before the rename. It is still deleted so an earlier copy
; cannot keep starting an old program at sign-in, elevated.
!define HUD_OLD_TASK "AMD Liquid HUD"

!macro NSIS_HOOK_PREINSTALL
  ; Waited on, not fired and forgotten: the install goes on to replace the
  ; program, and a task deleted a moment too late is a task left behind. The
  ; program is named by its full path in the system folder, never by bare name.
  DetailPrint "Removing the start-with-Windows task of any earlier build..."
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_OLD_TASK}" /F'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing the start-with-Windows task..."
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_TASK}" /F'
  ExecWait '"$SYSDIR\schtasks.exe" /Delete /TN "${HUD_OLD_TASK}" /F'

  ; The template deletes the app data folders under the user's profile with a
  ; recursive delete when the box is ticked, and it does so as administrator.
  ; The box is hidden, but a silent uninstall can still switch it on from the
  ; command line (/DELETEAPPDATA). Nothing in this installer deletes user data,
  ; so it is switched off here whatever asked for it.
  ; The template's other work in that same branch is the installer's own registry
  ; keys, so it is repeated here exactly, outside the branch.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
    DetailPrint "Delete app data was asked for and ignored: your settings and logs are kept."
    StrCpy $DeleteAppDataCheckboxState 0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
