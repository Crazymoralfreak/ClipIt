; This file is included before the installer pages are declared.

; The finish page offers a desktop shortcut; the box starts unticked.
; (A silent or passive install has no finish page and creates the shortcut
; unless it is run with /NS.)
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED

; "Start with Windows" is switched on in the settings of the application and
; written for the current user only. A real uninstall removes it, so Windows
; is not left starting a program that is gone; an update keeps what the user
; chose.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "ClipIt"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "ClipIt"
  ${EndIf}
!macroend

; ClipIt keeps its history and settings in %AppData%\ClipIt, not in the
; identifier-based folder that the stock uninstaller knows about. Remove it
; only when the user ticked "Delete the application data" and this is a real
; uninstall, not an update.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$APPDATA\ClipIt"
  ${EndIf}
!macroend
