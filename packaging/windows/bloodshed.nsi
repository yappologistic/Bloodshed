; Per-user installer: no administrator, no services, nothing outside the user's own folders.
; Built by packaging/windows/package.sh, which defines VERSION, APP_ID, HOMEPAGE, FILES and OUT.
; Silent use: setup.exe /S [/LOGIN] [/D=C:\path]. /LOGIN counts for a first install only. Uninstall.exe /S keeps settings, /PURGE removes them.
Unicode true
ManifestSupportedOS Win10
ManifestDPIAware true
ManifestLongPathAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetDateSave off
CRCCheck force

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include Sections.nsh
!include x64.nsh
!include WinVer.nsh
!include WinMessages.nsh

!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Bloodshed"

Name "Bloodshed"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Bloodshed"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "Bloodshed ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Bloodshed"
VIAddVersionKey "FileDescription" "Bloodshed setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-only"

!define MUI_ICON "${FILES}\bloodshed.ico"
!define MUI_UNICON "${FILES}\bloodshed.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\bloodshed.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Bloodshed"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Asks a running copy to quit, then waits for its file to be free. A copy that will not go stops
; the installer instead of leaving half of each version behind.
!macro CloseApp
  ${If} ${FileExists} "$INSTDIR\bloodshed.exe"
    nsExec::Exec /TIMEOUT=8000 '"$INSTDIR\bloodshed.exe" ctl quit'
    Pop $0
    StrCpy $1 0
    ${Do}
      ClearErrors
      FileOpen $0 "$INSTDIR\bloodshed.exe" a
      ${IfNot} ${Errors}
        FileClose $0
        ${ExitDo}
      ${EndIf}
      IntOp $1 $1 + 1
      ${If} $1 > 40
        SetErrorLevel 3
        MessageBox MB_OK|MB_ICONSTOP "Bloodshed is still running. Quit it, then try again." /SD IDOK
        Abort
      ${EndIf}
      Sleep 250
    ${Loop}
  ${EndIf}
!macroend

Section "Bloodshed" Main
  SectionIn RO
  !insertmacro CloseApp
  SetOutPath "$INSTDIR"
  File "${FILES}\bloodshed.exe"
  File "${FILES}\bloodshed_engine.dll"
  File "${FILES}\bloodshed.ico"
  File "${FILES}\LICENSE.txt"
  File "${FILES}\THIRD_PARTY_LICENSES.txt"
  File /nonfatal "${FILES}\THIRD_PARTY_NOTICES.md"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Bloodshed.lnk" "$INSTDIR\bloodshed.exe" "" "$INSTDIR\bloodshed.ico" 0 SW_SHOWNORMAL "" "A launcher and desktop toolkit"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Bloodshed"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\bloodshed.ico"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "yappologistic"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${HOMEPAGE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
SectionEnd

; The value is the one the app's own "Start at login" switch writes, so either can undo it.
Section /o "Start at login" Login
  WriteRegStr HKCU "${RUN_KEY}" "${APP_ID}" '"$INSTDIR\bloodshed.exe" --background'
SectionEnd

; Clearing the tick during an update has to mean something too.
Section "-Login off"
  ${IfNot} ${SectionIsSelected} ${Login}
    DeleteRegValue HKCU "${RUN_KEY}" "${APP_ID}"
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${Main} "The app, its engine and a Start Menu entry."
  !insertmacro MUI_DESCRIPTION_TEXT ${Login} "Bloodshed waits for its key from the moment you log in. You can change this in its settings."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    SetErrorLevel 2
    MessageBox MB_OK|MB_ICONSTOP "Bloodshed needs 64-bit Windows 10 or later." /SD IDOK
    Abort
  ${EndIf}
  ReadRegStr $1 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $1 == ""
    ${GetParameters} $0
    ClearErrors
    ${GetOptions} $0 "/LOGIN" $1
    ${IfNot} ${Errors}
      !insertmacro SelectSection ${Login}
    ${EndIf}
  ${EndIf}
  ; An update keeps the choice made before, here or in the app.
  ReadRegStr $1 HKCU "${RUN_KEY}" "${APP_ID}"
  ${If} $1 != ""
    !insertmacro SelectSection ${Login}
  ${EndIf}
FunctionEnd

Section "un.Bloodshed" UnMain
  SectionIn RO
  !insertmacro CloseApp
  ; Named one by one: the folder may be one the user chose, with other things in it.
  Delete "$INSTDIR\bloodshed.exe"
  Delete "$INSTDIR\bloodshed_engine.dll"
  Delete "$INSTDIR\bloodshed.ico"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD_PARTY_LICENSES.txt"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Bloodshed.lnk"
  DeleteRegValue HKCU "${RUN_KEY}" "${APP_ID}"
  DeleteRegValue HKCU "${APPROVED_KEY}" "${APP_ID}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  ; The name its notifications go by, which the app registers itself.
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APP_ID}"
SectionEnd

Section /o "un.Settings, clipboard history and notes" UnData
  RMDir /r "$LOCALAPPDATA\Bloodshed"
  RMDir /r "$APPDATA\Bloodshed"
SectionEnd

Function un.onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/PURGE" $1
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${UnData}
  ${EndIf}
FunctionEnd
