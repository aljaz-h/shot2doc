; Pre-install System Compatibility and Speed Check page for Shot2Doc.
; Runs instantaneously using Win32 System::Call + 64-bit registry reads before copying any files.

Var SysCheckDialog
Var SysCheckStatusLbl
Var SysCheckHintLbl
Var SysCheckBoldFont

Var SysCanRun
Var SysSlowWarn
Var SysBlockerMsg

Var SysOsMajor
Var SysOsBuild
Var SysOsText

Var SysCpuName
Var SysCpuThreads
Var SysHasAvx2
Var SysCpuText

Var SysRamMB
Var SysRamGB
Var SysRamText

Var SysDriveRoot
Var SysFreeDiskMB
Var SysFreeDiskGB
Var SysDiskText

Var SysWv2Ver
Var SysWv2Text

Var SysGpuName
Var SysGpuText
Var SysMinDiskMB

Function RunHardwareChecks
  StrCpy $SysCanRun 1
  StrCpy $SysSlowWarn 0
  StrCpy $SysBlockerMsg ""

  ; 1. OS architecture & Windows version (64-bit registry view)
  SetRegView 64
  ReadRegDWORD $SysOsMajor HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentMajorVersionNumber"
  ReadRegStr $SysOsBuild HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  ReadRegStr $SysCpuName HKLM "HARDWARE\DESCRIPTION\System\CentralProcessor\0" "ProcessorNameString"
  SetRegView lastused

  ${If} ${RunningX64}
    ${If} $SysOsMajor >= 10
      ${If} $SysOsBuild >= 22000
        StrCpy $SysOsText "[OK] Windows 11 (64-bit, build $SysOsBuild)"
      ${Else}
        ${If} $SysOsBuild != ""
          ${If} $SysOsBuild < 18362
            StrCpy $SysOsText "[Warn] Windows 10 (64-bit, older build $SysOsBuild)"
            StrCpy $SysSlowWarn 1
          ${Else}
            StrCpy $SysOsText "[OK] Windows 10 (64-bit, build $SysOsBuild)"
          ${EndIf}
        ${Else}
          StrCpy $SysOsText "[OK] Windows 10/11 (64-bit)"
        ${EndIf}
      ${EndIf}
    ${Else}
      StrCpy $SysOsText "[FAIL] Windows 10 or 11 (64-bit) is required"
      StrCpy $SysCanRun 0
      StrCpy $SysBlockerMsg "Windows 10/11 (64-bit) is required."
    ${EndIf}
  ${Else}
    StrCpy $SysOsText "[FAIL] 64-bit Windows is required (32-bit OS detected)"
    StrCpy $SysCanRun 0
    StrCpy $SysBlockerMsg "Shot2Doc requires 64-bit Windows."
  ${EndIf}

  ; 2. CPU name, logical thread count, and AVX2 capability
  trim_cpu_loop:
    StrCpy $0 $SysCpuName 1
    StrCmp $0 " " 0 trim_cpu_done
    StrCpy $SysCpuName $SysCpuName "" 1
    Goto trim_cpu_loop
  trim_cpu_done:
  ${If} $SysCpuName == ""
    StrCpy $SysCpuName "x64 processor"
  ${EndIf}
  ; Truncate long CPU names cleanly for the groupbox width
  StrLen $0 $SysCpuName
  ${If} $0 > 40
    StrCpy $SysCpuName $SysCpuName 37
    StrCpy $SysCpuName "$SysCpuName..."
  ${EndIf}

  System::Call '*(i, i, p, p, p, i, i, i, i) p .r0'
  System::Call 'kernel32::GetNativeSystemInfo(p r0)'
  System::Call '*$0(i, i, p, p, p, i .r1, i, i, i)'
  System::Free $0
  StrCpy $SysCpuThreads $1
  ${If} $SysCpuThreads == ""
  ${OrIf} $SysCpuThreads <= 0
    StrCpy $SysCpuThreads 1
  ${EndIf}

  ; PF_AVX2_INSTRUCTIONS_AVAILABLE = 40
  System::Call 'kernel32::IsProcessorFeaturePresent(i 40) i .r2'
  StrCpy $SysHasAvx2 $2

  ${If} $SysHasAvx2 <> 0
    ${If} $SysCpuThreads < 4
      StrCpy $SysCpuText "[Warn] $SysCpuName ($SysCpuThreads threads, AVX2)"
      StrCpy $SysSlowWarn 1
    ${Else}
      StrCpy $SysCpuText "[OK] $SysCpuName ($SysCpuThreads threads, AVX2)"
    ${EndIf}
  ${Else}
    StrCpy $SysCpuText "[Warn] $SysCpuName ($SysCpuThreads threads, no AVX2)"
    StrCpy $SysSlowWarn 1
  ${EndIf}

  ; 3. Physical RAM (GlobalMemoryStatusEx -> 64-bit bytes divided to MB)
  System::Call '*(i 64, i, l, l, l, l, l, l, l) p .r0'
  System::Call 'kernel32::GlobalMemoryStatusEx(p r0) i .r1'
  ${If} $1 <> 0
    System::Call '*$0(i, i, l .r2, l, l, l, l, l, l)'
    System::Int64Op $2 / 1048576
    Pop $SysRamMB
  ${Else}
    StrCpy $SysRamMB 0
  ${EndIf}
  System::Free $0

  ${If} $SysRamMB > 0
    IntOp $0 $SysRamMB + 512
    IntOp $SysRamGB $0 / 1024
    ${If} $SysRamMB < 4096
      StrCpy $SysRamText "[Warn] $SysRamGB GB RAM ($SysRamMB MB) - 4 GB+ recommended"
      StrCpy $SysSlowWarn 1
    ${Else}
      StrCpy $SysRamText "[OK] $SysRamGB GB RAM"
    ${EndIf}
  ${Else}
    StrCpy $SysRamText "[INFO] Physical memory size unavailable"
  ${EndIf}

  ; 4. Free disk space on target drive (600 MB Small / 750 MB Medium)
  !if "${SHOT2DOC_EDITION}" == "Medium"
    StrCpy $SysMinDiskMB 750
  !else
    StrCpy $SysMinDiskMB 600
  !endif

  StrCpy $SysDriveRoot "$INSTDIR" 3
  ${If} $SysDriveRoot == ""
    StrCpy $SysDriveRoot "C:\"
  ${EndIf}
  System::Call 'kernel32::GetDiskFreeSpaceExW(w "$SysDriveRoot", *l .r2, *l, *l) i .r1'
  ${If} $1 = 0
    StrCpy $SysDriveRoot "C:\"
    System::Call 'kernel32::GetDiskFreeSpaceExW(w "$SysDriveRoot", *l .r2, *l, *l) i .r1'
  ${EndIf}
  ${If} $1 <> 0
    System::Int64Op $2 / 1048576
    Pop $SysFreeDiskMB
    ${If} $SysFreeDiskMB >= 1024
      IntOp $SysFreeDiskGB $SysFreeDiskMB / 1024
      StrCpy $0 "$SysFreeDiskGB GB free on $SysDriveRoot"
    ${Else}
      StrCpy $0 "$SysFreeDiskMB MB free on $SysDriveRoot"
    ${EndIf}
    ${If} $SysFreeDiskMB < $SysMinDiskMB
      StrCpy $SysDiskText "[FAIL] $0 (need at least $SysMinDiskMB MB)"
      StrCpy $SysCanRun 0
      ${If} $SysBlockerMsg == ""
        StrCpy $SysBlockerMsg "At least $SysMinDiskMB MB of free disk space is required."
      ${Else}
        StrCpy $SysBlockerMsg "$SysBlockerMsg Also need $SysMinDiskMB MB free disk space."
      ${EndIf}
    ${Else}
      StrCpy $SysDiskText "[OK] $0"
    ${EndIf}
  ${Else}
    StrCpy $SysDiskText "[INFO] Could not check free space on $SysDriveRoot"
  ${EndIf}

  ; 5. GPU detection (DirectML DirectX 12 acceleration when available)
  StrCpy $SysGpuName ""
  SetRegView 64
  ReadRegStr $SysGpuName HKLM "SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0000" "DriverDesc"
  ${If} $SysGpuName == ""
  ${OrIf} $SysGpuName == "Microsoft Basic Display Adapter"
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0001" "DriverDesc"
    ${If} $0 != ""
      StrCpy $SysGpuName $0
    ${EndIf}
  ${EndIf}
  SetRegView lastused

  ${If} $SysGpuName != ""
  ${AndIf} $SysGpuName != "Microsoft Basic Display Adapter"
    StrLen $0 $SysGpuName
    ${If} $0 > 34
      StrCpy $SysGpuName $SysGpuName 31
      StrCpy $SysGpuName "$SysGpuName..."
    ${EndIf}
    StrCpy $SysGpuText "[OK] GPU: $SysGpuName (DirectML ready)"
  ${Else}
    StrCpy $SysGpuText "[INFO] No dedicated GPU detected - will use CPU"
  ${EndIf}

  ; 6. Microsoft WebView2 Runtime presence (bundled offline if missing)
  StrCpy $SysWv2Ver ""
  SetRegView 64
  ReadRegStr $SysWv2Ver HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $SysWv2Ver == ""
    ReadRegStr $SysWv2Ver HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  SetRegView lastused

  ${If} $SysWv2Ver != ""
    StrCpy $SysWv2Text "[OK] WebView2 Runtime already installed (v$SysWv2Ver)"
  ${Else}
    StrCpy $SysWv2Text "[INFO] WebView2 Runtime not found - will be installed offline"
  ${EndIf}
FunctionEnd

Function PageSystemCheck
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Abort
  ${EndIf}
  IfSilent 0 +2
    Abort

  Call RunHardwareChecks

  !insertmacro MUI_HEADER_TEXT "System Check - ${SHOT2DOC_EDITION} Edition" "Checking if your computer can run Shot2Doc (${SHOT2DOC_EDITION}) and how fast it will run."

  nsDialogs::Create 1018
  Pop $SysCheckDialog
  ${If} $SysCheckDialog == error
    Abort
  ${EndIf}

  CreateFont $SysCheckBoldFont "Segoe UI" 10 "700"

  ; Headline & speed tier estimate
  ${NSD_CreateLabel} 0 0 100% 14u ""
  Pop $SysCheckStatusLbl
  SendMessage $SysCheckStatusLbl ${WM_SETFONT} $SysCheckBoldFont 0

  ${NSD_CreateLabel} 0 16u 100% 20u ""
  Pop $SysCheckHintLbl

  ${If} $SysCanRun = 0
    SetCtlColors $SysCheckStatusLbl 0xB91C1C transparent
    ${NSD_SetText} $SysCheckStatusLbl "Cannot install Shot2Doc on this computer"
    ${NSD_SetText} $SysCheckHintLbl "$SysBlockerMsg"
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 0
  ${ElseIf} $SysSlowWarn = 1
    SetCtlColors $SysCheckStatusLbl 0x92400E transparent
    ${NSD_SetText} $SysCheckStatusLbl "Can run, but performance may be slow (you can still continue)"
    ${NSD_SetText} $SysCheckHintLbl "Estimated speed: ~6-12 sec per screenshot (~1-2 min for 10 screenshots)."
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 1
  ${ElseIf} $SysCpuThreads >= 6
  ${AndIf} $SysRamMB >= 7500
  ${AndIf} $SysHasAvx2 <> 0
    SetCtlColors $SysCheckStatusLbl 0x0F766E transparent
    ${NSD_SetText} $SysCheckStatusLbl "Ready to install - Estimated speed: Fast"
    ${NSD_SetText} $SysCheckHintLbl "Estimated speed: ~1.5-3 sec per screenshot (~15-30 sec for 10 screenshots)."
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 1
  ${Else}
    SetCtlColors $SysCheckStatusLbl 0x0F766E transparent
    ${NSD_SetText} $SysCheckStatusLbl "Ready to install - Estimated speed: Good"
    ${NSD_SetText} $SysCheckHintLbl "Estimated speed: ~3-5 sec per screenshot (~30-50 sec for 10 screenshots)."
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 1
  ${EndIf}

  ${NSD_CreateGroupBox} 0 38u 100% 98u "Detected hardware & requirements (${SHOT2DOC_EDITION} Edition)"
  Pop $0

  ${NSD_CreateLabel} 10u 49u 280u 12u "$SysOsText"
  Pop $0
  ${NSD_CreateLabel} 10u 62u 280u 12u "$SysCpuText"
  Pop $0
  ${NSD_CreateLabel} 10u 75u 280u 12u "$SysGpuText"
  Pop $0
  ${NSD_CreateLabel} 10u 88u 280u 12u "$SysRamText"
  Pop $0
  ${NSD_CreateLabel} 10u 101u 280u 12u "$SysDiskText"
  Pop $0
  ${NSD_CreateLabel} 10u 114u 280u 12u "$SysWv2Text"
  Pop $0

  nsDialogs::Show
FunctionEnd

Function PageSystemCheckLeave
  ${If} $SysCanRun = 0
    MessageBox MB_ICONSTOP|MB_OK "$SysBlockerMsg"
    Abort
  ${EndIf}
FunctionEnd
