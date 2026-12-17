!macro NSIS_HOOK_POSTINSTALL
  ; Ensure Visual C++ 2015-2022 x64 runtime is installed silently offline
  IfFileExists "$INSTDIR\redist\vc_redist.x64.exe" 0 +2
    nsExec::ExecToLog '"$INSTDIR\redist\vc_redist.x64.exe" /install /quiet /norestart'
!macroend
