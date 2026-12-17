; Simple File Viewer - NSIS installer script.
;
; Invoked by .github/workflows/release.yml with absolute paths so that the
; current working directory of makensis does not matter:
;
;   makensis -DAPP_VERSION=<version> -DAPP_DIR=<staging dir> -DOUTFILE=<output exe> setup.nsi
;
; APP_DIR must contain simple-file-viewer.exe and pdfium.dll.

!ifndef APP_VERSION
	!error "APP_VERSION must be defined (e.g. -DAPP_VERSION=0.1.0)"
!endif
!ifndef APP_DIR
	!error "APP_DIR must be defined (staging directory with the exe and pdfium.dll)"
!endif
!ifndef OUTFILE
	!error "OUTFILE must be defined (path of the installer exe to produce)"
!endif

Unicode true
Name "Simple File Viewer"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Simple File Viewer"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SimpleFileViewer"

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "Simple File Viewer"
	SetOutPath "$INSTDIR"
	File "${APP_DIR}\simple-file-viewer.exe"
	File "${APP_DIR}\pdfium.dll"

	; Uninstaller
	WriteUninstaller "$INSTDIR\Uninstall.exe"

	; Shortcuts
	CreateDirectory "$SMPROGRAMS\Simple File Viewer"
	CreateShortcut "$SMPROGRAMS\Simple File Viewer\Simple File Viewer.lnk" "$INSTDIR\simple-file-viewer.exe"
	CreateShortcut "$DESKTOP\Simple File Viewer.lnk" "$INSTDIR\simple-file-viewer.exe"

	; Add/Remove Programs entry (per-user install, no admin rights required)
	WriteRegStr HKCU "${REG_KEY}" "DisplayName" "Simple File Viewer"
	WriteRegStr HKCU "${REG_KEY}" "DisplayVersion" "${APP_VERSION}"
	WriteRegStr HKCU "${REG_KEY}" "Publisher" "SuperYuro"
	WriteRegStr HKCU "${REG_KEY}" "InstallLocation" "$INSTDIR"
	WriteRegStr HKCU "${REG_KEY}" "DisplayIcon" "$INSTDIR\simple-file-viewer.exe"
	WriteRegStr HKCU "${REG_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
	WriteRegStr HKCU "${REG_KEY}" "URLInfoAbout" "https://github.com/SuperYuro/simple-file-viewer"
	WriteRegDWORD HKCU "${REG_KEY}" "NoModify" 1
	WriteRegDWORD HKCU "${REG_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
	Delete "$INSTDIR\simple-file-viewer.exe"
	Delete "$INSTDIR\pdfium.dll"
	Delete "$INSTDIR\Uninstall.exe"
	RMDir "$INSTDIR"
	Delete "$DESKTOP\Simple File Viewer.lnk"
	Delete "$SMPROGRAMS\Simple File Viewer\Simple File Viewer.lnk"
	RMDir "$SMPROGRAMS\Simple File Viewer"
	DeleteRegKey HKCU "${REG_KEY}"
SectionEnd