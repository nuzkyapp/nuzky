; The installer adds the folder of nuzky.exe to the user's PATH and the uninstaller takes it out. Nuzky does it itself
; (crates/cli/src/command.rs), as NSIS cuts a long PATH off.
!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" installed'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" uninstalling'
  ${EndIf}
!macroend
