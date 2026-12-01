; Lets the shadow notes browser extension save into the notes folder: registers the
; app as the extension's helper with Chrome, Edge and Brave (per user, no admin),
; and removes that again on uninstall. The app also does this each time it starts.

!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --register-browser-helper'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --unregister-browser-helper'
!macroend
