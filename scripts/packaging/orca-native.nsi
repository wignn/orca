!include "MUI2.nsh"

Unicode True

!ifndef PRODUCT_VERSION
  !define PRODUCT_VERSION "3.0.2"
!endif
!ifndef STAGE_DIR
  !error "STAGE_DIR must be defined when invoking makensis"
!endif
!ifndef ICON_PATH
  !define ICON_PATH "${STAGE_DIR}\icon.ico"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "ORCA-Enterprise_${PRODUCT_VERSION}_x64-setup.exe"
!endif

!define PRODUCT_NAME "ORCA Enterprise"
!define PRODUCT_PUBLISHER "wignn"
!define UNINSTALL_REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ORCAEnterprise"
!define APP_REG_KEY "Software\ORCA Enterprise"

Name "${PRODUCT_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\ORCA Enterprise"
InstallDirRegKey HKCU "${APP_REG_KEY}" "Install_Dir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\orca-app.exe"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "ORCA Enterprise (Required)" SecMain
  SectionIn RO

  ; Ensure any running ORCA Enterprise instance exits before replacing files during silent updates
  nsExec::ExecToStack 'taskkill /IM "orca-app.exe" /F'
  Pop $0
  Pop $1
  Sleep 400

  SetOutPath "$INSTDIR"
  File /r "${STAGE_DIR}\*.*"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\ORCA Enterprise"
  CreateShortcut "$SMPROGRAMS\ORCA Enterprise\ORCA Enterprise.lnk" "$INSTDIR\orca-app.exe" "" "$INSTDIR\icon.ico" 0
  CreateShortcut "$SMPROGRAMS\ORCA Enterprise\Uninstall ORCA Enterprise.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\icon.ico" 0
  CreateShortcut "$DESKTOP\ORCA Enterprise.lnk" "$INSTDIR\orca-app.exe" "" "$INSTDIR\icon.ico" 0

  WriteRegStr HKCU "${APP_REG_KEY}" "Install_Dir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${UNINSTALL_REG_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_REG_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_REG_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::ExecToStack 'taskkill /IM "orca-app.exe" /F'
  Pop $0
  Pop $1
  Sleep 300

  Delete "$DESKTOP\ORCA Enterprise.lnk"
  Delete "$SMPROGRAMS\ORCA Enterprise\ORCA Enterprise.lnk"
  Delete "$SMPROGRAMS\ORCA Enterprise\Uninstall ORCA Enterprise.lnk"
  RMDir "$SMPROGRAMS\ORCA Enterprise"

  RMDir /r "$INSTDIR"

  DeleteRegKey HKCU "${UNINSTALL_REG_KEY}"
  DeleteRegKey HKCU "${APP_REG_KEY}"
SectionEnd
