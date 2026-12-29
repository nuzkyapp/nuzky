; The installer adds the folder of nuzky.exe to the user's PATH and the uninstaller takes it out. Nuzky does it itself
; (crates/cli/src/command.rs), as NSIS cuts a long PATH off.
!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" installed'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
  ${AndIf} ${Cmd} `MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "Also delete the projects kept in Nuzky, the voice-overs recorded in it, and the videos sent to it from your phone or downloaded from YouTube? This can't be undone.$\n$\nEverything else Nuzky keeps goes too, such as AI chats, transcripts, templates, your style, voices and models. Videos you opened from this computer and exported files stay.$\n$\nNo uninstalls Nuzky and keeps all of its data." /SD IDNO IDNO`
    StrCpy $DeleteAppDataCheckboxState 0
  ${EndIf}
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" uninstalling'
  ${EndIf}
!macroend

; Tauri deletes only the folders named by the app's identifier; Nuzky keeps its data and its cache in `nuzky`.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$APPDATA\nuzky"
    RMDir /r "$LOCALAPPDATA\nuzky"
  ${EndIf}
!macroend
