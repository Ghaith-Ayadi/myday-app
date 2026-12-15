; MyDay's own steps in the Windows installer (bundle.windows.nsis.installerHooks).

; A MyDay that has stopped responding can't be closed politely, and the installer then refuses to
; update or uninstall ("Insufficient permissions to close MyDay"). Ending it first lets both go on.
!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /T /IM myday.exe'
  Sleep 500
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /T /IM myday.exe'
  Sleep 500
!macroend

; "Delete the application data" removes the folders named after the bundle id, but MyDay keeps
; its day in %APPDATA%\Myday (src-tauri/src/store.rs), so remove that too when it is ticked.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RmDir /r "$APPDATA\Myday"
  ${EndIf}
!macroend
