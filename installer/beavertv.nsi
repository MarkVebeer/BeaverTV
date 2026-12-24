; The installer: one file for one Windows user, without administrator rights.
; build.ps1 gathers the files and runs it:
;   makensis -DVERSION=1.2.3 -DFILES=<folder> -DOUT=<setup.exe> beavertv.nsi
; Setup.exe /S installs without a window.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!include MUI2.nsh
!include x64.nsh
!include WinVer.nsh
!include FileFunc.nsh

!define NAME "BeaverTV"
!define EXE "BeaverTV.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
; The app's name up to version 0.2.0. Setup replaces it.
!define OLD_NAME "TV kliens"
!define OLD_EXE "tv-kliens.exe"
!define OLD_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLD_NAME}"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "${NAME} setup"
VIAddVersionKey LegalCopyright "MIT license, see the licenses folder"

!define MUI_ICON "${FILES}\beavertv.ico"
!define MUI_UNICON "${FILES}\beavertv.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "YouTube, Jellyfin and Moonlight on your TV, made for a remote.$\r$\n$\r$\nThe video player (mpv) is included. For games, also install Moonlight.$\r$\n$\r$\nChoose Next to continue."
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var OldDir ; Where the old app is, or empty

; A program that runs cannot be written to.
!macro WAIT_FOR_CLOSE PROGRAM APP HOW
  ${If} ${FileExists} "${PROGRAM}"
    ${Do}
      ClearErrors
      FileOpen $0 "${PROGRAM}" a
      ${IfNot} ${Errors}
        FileClose $0
        ${ExitDo}
      ${EndIf}
      ; Without a window there is nobody to ask.
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is running. ${HOW}, then choose Retry." /SD IDCANCEL IDRETRY +3
        SetErrorLevel 2
        Quit
    ${Loop}
    ; mpv ends together with the app, but not in the same moment.
    Sleep 500
  ${EndIf}
!macroend
!define CLOSE "Press the menu button on its home screen and choose Exit ${NAME}"

Section "${NAME}" MAIN
  SectionIn RO
  !insertmacro WAIT_FOR_CLOSE "$INSTDIR\${EXE}" "${NAME}" "${CLOSE}"
  !insertmacro WAIT_FOR_CLOSE "$INSTDIR\mpv\mpv.exe" "The video player of ${NAME}" "${CLOSE}"
  ${If} $OldDir != ""
    !insertmacro WAIT_FOR_CLOSE "$OldDir\${OLD_EXE}" "${OLD_NAME}" "Close it with Alt+F4"
  ${EndIf}
  SetOutPath "$INSTDIR"
  File "${FILES}\${EXE}"
  File "${FILES}\beavertv.ico"
  SetOutPath "$INSTDIR\mpv"
  File "${FILES}\mpv\*.*"
  SetOutPath "$INSTDIR\licenses"
  File "${FILES}\licenses\*.*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\beavertv.ico"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\beavertv.ico"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "MarkVebeer"
  WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/MarkVebeer/beavertv"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" "$0"
SectionEnd

; Only now, with the new app in place. Sign-ins and settings stay, and the new
; app takes them over at its first start.
Section "-old app"
  ${If} $OldDir != ""
    DetailPrint "Removing ${OLD_NAME}"
    ${If} $OldDir == $INSTDIR
      ; The old uninstaller would take the new mpv along.
      Delete "$OldDir\${OLD_EXE}"
      Delete "$OldDir\tv-kliens.ico"
      Delete "$DESKTOP\${OLD_NAME}.lnk"
      Delete "$SMPROGRAMS\${OLD_NAME}.lnk"
      DeleteRegKey HKCU "${OLD_UNINSTALL}"
    ${Else}
      ; With _?= it runs in place, so ExecWait really waits. It then cannot
      ; delete itself.
      ClearErrors
      ExecWait '"$OldDir\uninstall.exe" /S _?=$OldDir' $0
      ${If} ${Errors}
      ${OrIf} $0 != 0
        DetailPrint "${OLD_NAME} could not be removed. Uninstall it in Windows' settings."
      ${Else}
        Delete "$OldDir\uninstall.exe"
        RMDir "$OldDir"
      ${EndIf}
    ${EndIf}
    ; Never start both with Windows. .onInit has read the choice.
    DeleteRegValue HKCU "${RUN}" "${OLD_NAME}"
    ClearErrors
  ${EndIf}
SectionEnd

Section "Desktop shortcut" DESKTOP
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\beavertv.ico"
SectionEnd

Section /o "Start with Windows" AUTOSTART
  WriteRegStr HKCU "${RUN}" "${NAME}" '"$INSTDIR\${EXE}"'
SectionEnd

; What is not ticked goes away, so an update can also turn it off.
Section "-unticked"
  ${IfNot} ${SectionIsSelected} ${DESKTOP}
    Delete "$DESKTOP\${NAME}.lnk"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${AUTOSTART}
    DeleteRegValue HKCU "${RUN}" "${NAME}"
  ${EndIf}
SectionEnd

!macro KEEP_CHOICES APP
  ${IfNot} ${FileExists} "$DESKTOP\${APP}.lnk"
    !insertmacro UnselectSection ${DESKTOP}
  ${EndIf}
  ReadRegStr $0 HKCU "${RUN}" "${APP}"
  ${If} $0 != ""
    !insertmacro SelectSection ${AUTOSTART}
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "${NAME} needs 64-bit Windows 10 or 11." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ReadRegStr $OldDir HKCU "${OLD_UNINSTALL}" "InstallLocation"
  ${IfNot} ${FileExists} "$OldDir\uninstall.exe"
    StrCpy $OldDir ""
  ${EndIf}
  ; An update starts with what was chosen before, also under the old name.
  ReadRegStr $0 HKCU "${UNINSTALL}" "InstallLocation"
  ${If} $0 != ""
    !insertmacro KEEP_CHOICES "${NAME}"
  ${ElseIf} $OldDir != ""
    !insertmacro KEEP_CHOICES "${OLD_NAME}"
  ${EndIf}
FunctionEnd

; What was installed and what the app has downloaded. Sign-ins and settings
; stay, and so does the place in each video. An update does not come here.
Section "Uninstall"
  !insertmacro WAIT_FOR_CLOSE "$INSTDIR\${EXE}" "${NAME}" "${CLOSE}"
  DeleteRegValue HKCU "${RUN}" "${NAME}"
  Delete "$DESKTOP\${NAME}.lnk"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  RMDir /r "$INSTDIR\mpv"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\beavertv.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  RMDir /r "$LOCALAPPDATA\BeaverTV\cache"
  RMDir /r "$LOCALAPPDATA\catfyn\cache"
  RMDir /r "$LOCALAPPDATA\cattube\cache"
  RMDir /r "$LOCALAPPDATA\cattube\data\yt-dlp"
  Delete "$LOCALAPPDATA\cattube\data\deno.exe"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
