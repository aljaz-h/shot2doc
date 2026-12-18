!macro NSIS_HOOK_POSTINSTALL
  ; Ensure Visual C++ 2015-2022 x64 runtime is installed silently offline
  IfFileExists "$INSTDIR\redist\vc_redist.x64.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\redist\vc_redist.x64.exe" /install /quiet /norestart'
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  !undef MUI_FINISHPAGE_RUN_FUNCTION
  !define MUI_FINISHPAGE_RUN_FUNCTION LaunchShot2Doc

  Function LaunchShot2Doc
    ; Try Tauri's RunAsUser first to drop UAC elevation when supported
    nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
    ; Fallback if RunAsUser silently failed (e.g., Windows Secondary Logon `seclogon` service disabled)
    Sleep 400
    nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
    Pop $R0
    ${If} $R0 <> 0
      SetOutPath "$INSTDIR"
      Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
    ${EndIf}
  FunctionEnd
!macroend
