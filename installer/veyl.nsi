; Builds the Windows installer:
;   makensis -DVERSION=0.8.0 -DFILES=folder -DOUT=Veyl-Setup.exe installer/veyl.nsi
; FILES holds veyl.exe, veyl-host.exe, extension\ and START-HERE.txt.
;
; Installs for the current user only, so it never asks for administrator
; rights. Vaults live elsewhere, in %LOCALAPPDATA%\Veyl, and are never touched.

Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Veyl"

Name "Veyl"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Veyl"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
SetCompressor /SOLID lzma
ManifestDPIAware true

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Veyl"
VIAddVersionKey FileDescription "Veyl setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright "Veyl"

!define MUI_ICON "..\veyl-desktop\assets\veyl.ico"
!define MUI_UNICON "..\veyl-desktop\assets\veyl.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_WELCOMEPAGE_TITLE "Welcome to Veyl"
!define MUI_WELCOMEPAGE_TEXT "This installs Veyl ${VERSION} for your Windows account.$\r$\n$\r$\nIf you already use Veyl, your vaults and settings stay as they are.$\r$\n$\r$\nPlease do not keep real passwords in it yet: it has not had an independent security review."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\veyl.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Veyl"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\START-HERE.txt"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Show how to add the browser extension"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "This removes the Veyl app. Your vaults stay on this computer, in $LOCALAPPDATA\Veyl, in case you come back."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Windows cannot replace or delete a program that is running.
!macro WaitUntilClosed un
Function ${un}WaitUntilClosed
  again:
  ClearErrors
  IfFileExists "$INSTDIR\veyl.exe" 0 done
  FileOpen $0 "$INSTDIR\veyl.exe" a
  IfErrors open
  FileClose $0
  IfFileExists "$INSTDIR\veyl-host.exe" 0 done
  FileOpen $0 "$INSTDIR\veyl-host.exe" a
  IfErrors open
  FileClose $0
  Goto done
  open:
  MessageBox MB_RETRYCANCEL|MB_ICONINFORMATION "Veyl is still running. Right-click its icon by the clock and choose Quit Veyl, then choose Retry." /SD IDCANCEL IDRETRY again
  SetErrorLevel 1
  Quit
  done:
  ClearErrors
FunctionEnd
!macroend
!insertmacro WaitUntilClosed ""
!insertmacro WaitUntilClosed "un."

Section
  Call WaitUntilClosed
  SetOutPath "$INSTDIR"
  File "${FILES}\veyl.exe"
  File "${FILES}\veyl-host.exe"
  File "${FILES}\START-HERE.txt"
  ; Files that a newer extension no longer has must not stay behind.
  RMDir /r "$INSTDIR\extension"
  File /r "${FILES}\extension"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Veyl.lnk" "$INSTDIR\veyl.exe"

  WriteRegStr HKCU "${KEY}" "DisplayName" "Veyl"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\veyl.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  Call un.WaitUntilClosed
  ; Named one by one: the folder may be one that held other things already.
  Delete "$INSTDIR\veyl.exe"
  Delete "$INSTDIR\veyl-host.exe"
  Delete "$INSTDIR\START-HERE.txt"
  RMDir /r "$INSTDIR\extension"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Veyl.lnk"
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\app.veyl.host"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\app.veyl.host"
  ; Only if it starts this copy, not another one kept somewhere else.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Veyl"
  ${If} $0 == '"$INSTDIR\veyl.exe" --background'
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Veyl"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "Veyl"
  ${EndIf}
  RMDir /r "$LOCALAPPDATA\Veyl\browser"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
