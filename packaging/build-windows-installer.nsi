; NSIS per-user installer for TSS PDF v1.0 (Windows 10+ x64, ordinary desktop account)
; Preserves per-user AppData (catalog, preferences, tags, definitions, OCR packs) on upgrade.

!define APP_NAME "TSS PDF"
!ifndef APP_VERSION
  !define APP_VERSION "1.0.0"
!endif
!define INSTALL_DIR "$LOCALAPPDATA\TSS-PDF"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "..\dist\TSS-PDF-${APP_VERSION}-windows-x64-setup.exe"
InstallDir "${INSTALL_DIR}"
RequestExecutionLevel user

Section "Install"
  SetOutPath "$INSTDIR"
  File "..\target\release\tss-pdf.exe"
  File "..\target\release\tss-pdf-desktop.exe"
  CreateDirectory "$INSTDIR\clamav"
  CreateDirectory "$INSTDIR\tessdata"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\tss-pdf-desktop.exe"
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$INSTDIR\tss-pdf.exe"
  Delete "$INSTDIR\tss-pdf-desktop.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
