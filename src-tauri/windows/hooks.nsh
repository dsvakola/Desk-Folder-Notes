; Desk & Folder Notes installer hooks.
; The right-click entries are written by the app itself (per user, HKCU) on first run.
; Before installing or removing, the running program is asked to close, so its tray icon
; goes away with it; the uninstaller then removes the entries it made.

!macro DFN_CLOSE_RUNNING
  IfFileExists "$INSTDIR\DeskFolderNotes.exe" 0 +3
    ExecWait '"$INSTDIR\DeskFolderNotes.exe" --quit'
    Sleep 1500
  nsExec::Exec 'taskkill /F /IM DeskFolderNotes.exe'
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DFN_CLOSE_RUNNING
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DFN_CLOSE_RUNNING
  DeleteRegKey HKCU "Software\Classes\DesktopBackground\Shell\DeskFolderNotes"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\DeskFolderNotes"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Desk and Folder Notes"
  nsExec::Exec 'schtasks /Delete /TN "Desk and Folder Notes Start" /F'
  Pop $0
!macroend
