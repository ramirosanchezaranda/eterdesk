; makensis instalador.nsi  →  dist\eterDesk-Setup.exe   (por usuario, sin administrador)
Target amd64-unicode
Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!define BIN "target/x86_64-pc-windows-gnu/release"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\eterDesk"
Name "eterDesk"
OutFile "dist/eterDesk-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\eterDesk"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "0.5.2.0"
VIAddVersionKey /LANG=0 "ProductName" "eterDesk"
VIAddVersionKey /LANG=0 "FileDescription" "Instalador de eterDesk"
VIAddVersionKey /LANG=0 "CompanyName" "eterCore"
VIAddVersionKey /LANG=0 "LegalCopyright" "eterCore"
VIAddVersionKey /LANG=0 "FileVersion" "0.5.2"
!define MUI_ICON "res/eterdesk.ico"
!define MUI_UNICON "res/eterdesk.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "res/lateral.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "res/cabecera.bmp"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\dock.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir eterDesk ahora"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SpanishInternational"

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "eterDesk necesita Windows 10 u 11 de 64 bits."
    Abort
  ${EndIf}
FunctionEnd

Section "eterDesk (dock, archivos y recursos)"
  SectionIn RO
  ; actualización: cerrar lo que esté abierto y devolver la barra de Windows
  ${If} ${FileExists} "$INSTDIR\dock.exe"
    ExecWait '"$INSTDIR\dock.exe" --quit'
    Sleep 800
  ${EndIf}
  SetOutPath "$INSTDIR"
  File "${BIN}/dock.exe"
  File "${BIN}/eterdesk.exe"
  File "/oname=Licencia Inter Tight.txt" "res/fonts/OFL.txt"
  File "/oname=Licencia ZT Formom.txt" "res/fonts/ZTFormom-licencia.txt"
  CreateDirectory "$SMPROGRAMS\eterDesk"
  CreateShortCut "$SMPROGRAMS\eterDesk\eterDesk Dock.lnk" "$INSTDIR\dock.exe"
  CreateShortCut "$SMPROGRAMS\eterDesk\eterDesk Archivos.lnk" "$INSTDIR\eterdesk.exe"
  CreateShortCut "$SMPROGRAMS\eterDesk\eterDesk Ajustes.lnk" "$INSTDIR\eterdesk.exe" "--ajustes"
  CreateShortCut "$SMPROGRAMS\eterDesk\eterDesk Recursos.lnk" "$INSTDIR\eterdesk.exe" "--recursos"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "eterDesk"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "0.5.2"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "eterCore"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\dock.exe"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Desinstalar.exe"'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" 7000
SectionEnd

Section "Iniciar el dock con Windows"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "eterDesk" '"$INSTDIR\dock.exe"'
SectionEnd

Section "Uninstall"
  ${If} ${FileExists} "$APPDATA\eterDesk\windows.json"
    MessageBox MB_YESNO|MB_ICONQUESTION "¿Volver también Windows a como estaba antes de los cambios hechos desde Ajustes?" /SD IDYES IDNO +2
    ExecWait '"$INSTDIR\eterdesk.exe" --deshacer-windows'
  ${EndIf}
  ExecWait '"$INSTDIR\dock.exe" --uninstall'
  Sleep 800
  Delete "$INSTDIR\dock.exe"
  Delete "$INSTDIR\eterdesk.exe"
  Delete "$INSTDIR\Licencia Inter Tight.txt"
  Delete "$INSTDIR\Licencia ZT Formom.txt"
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\eterDesk\*.lnk"
  RMDir "$SMPROGRAMS\eterDesk"
  Delete "$APPDATA\eterDesk\*.json"
  Delete "$APPDATA\eterDesk\error.log"
  Delete "$APPDATA\eterDesk\pasar\*.*"
  RMDir "$APPDATA\eterDesk\pasar"
  Delete "$LOCALAPPDATA\eterDesk\indice.*"
  RMDir "$LOCALAPPDATA\eterDesk"
  ; los fondos creados quedan si están en uso: Windows guarda su propia copia
  RMDir "$APPDATA\eterDesk"
  DeleteRegKey HKCU "${UNKEY}"
SectionEnd
