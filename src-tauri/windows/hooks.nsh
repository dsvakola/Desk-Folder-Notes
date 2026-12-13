; Memory Notes installer hooks.
; The right-click entries are written by the app itself (per user, HKCU) on first run.
; The uninstaller removes them, together with the sign-in start entry.

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\DesktopBackground\Shell\MemoryNotes"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\MemoryNotes"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Memory Notes"
  nsExec::Exec 'schtasks /Delete /TN "Memory Notes Start" /F'
!macroend
