; Instalador de Zas. Se instala por usuario, sin permisos de administrador.
; Se compila en el flujo de GitHub (.github/workflows/windows.yml): makensis -DVERSION=x.y.z installer/installer.nsi
;
; Silencioso: Zas-Plus-Setup-${VERSION}.exe /S [/EFECTO=1]

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"
!include "WinMessages.nsh"

!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "Software\Zas"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"

Name "Zas"
OutFile "..\dist\Zas-Plus-Setup-${VERSION}.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Zas"
InstallDirRegKey HKCU "Software\Zas" "Carpeta"
SetCompressor /SOLID lzma
ManifestDPIAware true
BrandingText "Zas ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Zas Plus"
VIAddVersionKey "FileDescription" "Zas Plus Setup"
VIAddVersionKey "LegalCopyright" "GPL-3.0"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define CLASES "Software\Classes"
!define DESINSTALAR "Software\Microsoft\Windows\CurrentVersion\Uninstall\Zas"
!define RUTAS "Software\Microsoft\Windows\CurrentVersion\App Paths\zas.exe"

; 将安装目录作为独立项加入当前用户 PATH，已存在时不重复添加。
!macro ADD_TO_USER_PATH
  ReadRegStr $R0 HKCU "Environment" "Path"
  StrCmp $R0 "" add_path_single
  StrCpy $R1 ";$R0;"
  StrCpy $R5 ";$INSTDIR;"
  StrLen $R6 $R5
  StrLen $R7 $R1
  StrCpy $R3 0
  IntOp $R8 $R7 - $R6
  add_path_loop:
    IntCmp $R3 $R8 add_path_check add_path_check add_path_write
  add_path_check:
    StrCpy $R4 $R1 $R6 $R3
    StrCmp $R4 $R5 add_path_done
    IntOp $R3 $R3 + 1
    Goto add_path_loop
  add_path_write:
    WriteRegExpandStr HKCU "Environment" "Path" "$R0;$INSTDIR"
    Goto add_path_broadcast
  add_path_single:
    WriteRegExpandStr HKCU "Environment" "Path" "$INSTDIR"
  add_path_broadcast:
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=3000
    Goto add_path_done
  add_path_done:
!macroend

; 从当前用户 PATH 中精确移除安装目录，保留其他路径项。
!macro REMOVE_FROM_USER_PATH
  ReadRegStr $R0 HKCU "Environment" "Path"
  StrCmp $R0 "" remove_path_done
  StrLen $R7 $R0
  StrCpy $R3 0
  StrCpy $R5 ""
  StrCpy $R2 ""
  StrCpy $R6 0
  remove_path_loop:
    IntCmp $R3 $R7 remove_path_last remove_path_char remove_path_last
  remove_path_char:
    StrCpy $R4 $R0 1 $R3
    StrCmp $R4 ";" remove_path_segment
    StrCpy $R2 "$R2$R4"
    IntOp $R3 $R3 + 1
    Goto remove_path_loop
  remove_path_segment:
    StrCmp $R2 "" remove_path_segment_skip
    StrCmp $R2 "$INSTDIR" remove_path_segment_skip
    StrCmp $R6 "0" remove_path_first
    StrCpy $R5 "$R5;$R2"
    Goto remove_path_added
  remove_path_first:
    StrCpy $R5 "$R2"
  remove_path_added:
    StrCpy $R6 1
  remove_path_segment_skip:
    StrCpy $R2 ""
    IntOp $R3 $R3 + 1
    Goto remove_path_loop
  remove_path_last:
    StrCmp $R2 "" remove_path_commit
    StrCmp $R2 "$INSTDIR" remove_path_commit
    StrCmp $R6 "0" remove_path_last_first
    StrCpy $R5 "$R5;$R2"
    Goto remove_path_commit
  remove_path_last_first:
    StrCpy $R5 "$R2"
  remove_path_commit:
    StrCmp $R0 $R5 remove_path_done
    StrCmp $R5 "" remove_path_delete
    WriteRegExpandStr HKCU "Environment" "Path" "$R5"
    Goto remove_path_broadcast
  remove_path_delete:
    DeleteRegValue HKCU "Environment" "Path"
  remove_path_broadcast:
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=3000
    Goto remove_path_done
  remove_path_done:
!macroend

; --- Páginas -------------------------------------------------------------------------------------

!define MUI_ICON "..\assets\zas.ico"
!define MUI_UNICON "..\assets\zas.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "..\assets\installer.bmp"
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_ABORTWARNING

!define MUI_FINISHPAGE_TITLE "$(T_LISTO)"
!define MUI_FINISHPAGE_TEXT "$(T_PREDETERMINADO)"
!define MUI_FINISHPAGE_TEXT_LARGE
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(T_ABRIR_CONFIGURACION)"
!define MUI_FINISHPAGE_RUN_FUNCTION ElegirPredeterminado
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

LangString T_LISTO ${LANG_SIMPCHINESE} "Zas 已准备就绪"
LangString T_PREDETERMINADO ${LANG_SIMPCHINESE} "Windows 需要你自行选择默认图片查看器。$\r$\n$\r$\n在接下来打开的设置页面中，为需要的格式选择 Zas：JPG、PNG、WebP、GIF、BMP、HEIC、AVIF 和 SVG。"
LangString T_ABRIR_CONFIGURACION ${LANG_SIMPCHINESE} "将 Zas 设为默认图片查看器"
LangString T_EFECTO ${LANG_SIMPCHINESE} "开屏动画"
LangString T_QUE_ES_ZAS ${LANG_SIMPCHINESE} "简洁、极速的图片查看器。"
LangString T_QUE_ES_EFECTO ${LANG_SIMPCHINESE} "图片从双击的位置展开；之后随时可按 E 切换开屏效果。"
LangString T_DESCRIPCION ${LANG_SIMPCHINESE} "简洁、极速的图片查看器。"
LangString T_IMAGEN ${LANG_SIMPCHINESE} "图片"
LangString T_SISTEMA ${LANG_SIMPCHINESE} "Zas 需要 64 位 Windows 10 或更高版本。"
LangString T_CERRAR ${LANG_SIMPCHINESE} "Zas 正在运行，安装将先关闭它。"
LangString T_NO_CIERRA ${LANG_SIMPCHINESE} "Zas 仍在运行，请先关闭后重试。"

LangString T_LISTO ${LANG_SPANISH} "Zas está listo"
LangString T_LISTO ${LANG_ENGLISH} "Zas is ready"
LangString T_PREDETERMINADO ${LANG_SPANISH} "Windows pide que seas vos quien elija el visor predeterminado.$\r$\n$\r$\nEn la Configuración que se abre a continuación, elegí Zas para los formatos que quieras: JPG, PNG, WebP, GIF, BMP, HEIC, AVIF y SVG."
LangString T_PREDETERMINADO ${LANG_ENGLISH} "Windows asks you to choose the default viewer yourself.$\r$\n$\r$\nIn the Settings page that opens next, pick Zas for the formats you want: JPG, PNG, WebP, GIF, BMP, HEIC, AVIF and SVG."
LangString T_ABRIR_CONFIGURACION ${LANG_SPANISH} "Elegir Zas como visor predeterminado"
LangString T_ABRIR_CONFIGURACION ${LANG_ENGLISH} "Choose Zas as the default viewer"
LangString T_EFECTO ${LANG_SPANISH} "Efecto de apertura"
LangString T_EFECTO ${LANG_ENGLISH} "Opening effect"
LangString T_QUE_ES_ZAS ${LANG_SPANISH} "El visor de imágenes."
LangString T_QUE_ES_ZAS ${LANG_ENGLISH} "The image viewer."
LangString T_QUE_ES_EFECTO ${LANG_SPANISH} "La foto crece desde donde hiciste doble clic. Se cambia cuando quieras con la tecla E."
LangString T_QUE_ES_EFECTO ${LANG_ENGLISH} "The photo grows from where you double-clicked. Press E in Zas to change it at any time."
LangString T_DESCRIPCION ${LANG_SPANISH} "Visor de imágenes simple y muy rápido."
LangString T_DESCRIPCION ${LANG_ENGLISH} "A simple, very fast image viewer."
LangString T_IMAGEN ${LANG_SPANISH} "Imagen"
LangString T_IMAGEN ${LANG_ENGLISH} "Image"
LangString T_SISTEMA ${LANG_SPANISH} "Zas necesita Windows 10 o posterior, de 64 bits."
LangString T_SISTEMA ${LANG_ENGLISH} "Zas needs 64-bit Windows 10 or later."
LangString T_CERRAR ${LANG_SPANISH} "Zas está abierto y se va a cerrar para continuar."
LangString T_CERRAR ${LANG_ENGLISH} "Zas is open and will be closed to continue."
LangString T_NO_CIERRA ${LANG_SPANISH} "Zas sigue abierto. Cerralo y probá de nuevo."
LangString T_NO_CIERRA ${LANG_ENGLISH} "Zas is still open. Close it and try again."

; --- Formatos ------------------------------------------------------------------------------------

; Aplica una macro a cada extensión. Una prueba del núcleo verifica que sean las que lee el visor.
!macro POR_EXTENSION ACCION
  !insertmacro ${ACCION} "jpg" "JPEG"
  !insertmacro ${ACCION} "jpeg" "JPEG"
  !insertmacro ${ACCION} "jpe" "JPEG"
  !insertmacro ${ACCION} "jfif" "JPEG"
  !insertmacro ${ACCION} "png" "PNG"
  !insertmacro ${ACCION} "webp" "WebP"
  !insertmacro ${ACCION} "gif" "GIF"
  !insertmacro ${ACCION} "bmp" "BMP"
  !insertmacro ${ACCION} "heic" "HEIC"
  !insertmacro ${ACCION} "heif" "HEIC"
  !insertmacro ${ACCION} "hif" "HEIC"
  !insertmacro ${ACCION} "avif" "AVIF"
  !insertmacro ${ACCION} "svg" "SVG"
!macroend

!macro REGISTRAR EXT TIPO
  WriteRegStr HKCU "${CLASES}\Zas.${TIPO}" "" "$(T_IMAGEN) ${TIPO}"
  WriteRegStr HKCU "${CLASES}\Zas.${TIPO}\DefaultIcon" "" "$INSTDIR\zas.exe,0"
  WriteRegStr HKCU "${CLASES}\Zas.${TIPO}\shell\open\command" "" '"$INSTDIR\zas.exe" "%1"'
  WriteRegStr HKCU "${CLASES}\.${EXT}\OpenWithProgids" "Zas.${TIPO}" ""
  WriteRegStr HKCU "${CLASES}\Applications\zas.exe\SupportedTypes" ".${EXT}" ""
  WriteRegStr HKCU "Software\Zas\Capabilities\FileAssociations" ".${EXT}" "Zas.${TIPO}"
!macroend

; Deja las claves de cada extensión: son de Windows y las comparten otros programas.
!macro OLVIDAR EXT TIPO
  DeleteRegValue HKCU "${CLASES}\.${EXT}\OpenWithProgids" "Zas.${TIPO}"
  DeleteRegKey HKCU "${CLASES}\Zas.${TIPO}"
!macroend

!define SHCNE_ASSOCCHANGED 0x08000000
!macro AVISAR_AL_EXPLORADOR
  System::Call 'shell32::SHChangeNotify(i ${SHCNE_ASSOCCHANGED}, i 0, p 0, p 0)'
!macroend

!define /ifndef SYNCHRONIZE 0x00100000
; Zas no guarda nada pendiente: cerrarlo no pierde trabajo.
!macro CERRAR_ZAS
  FindWindow $0 "Zas"
  ${If} $0 P<> 0
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "$(T_CERRAR)" /SD IDOK IDOK +2
    Abort
    ${For} $1 1 10
      FindWindow $0 "Zas"
      ${If} $0 P= 0
        ${Break}
      ${EndIf}
      ; Se espera al proceso y no a la ventana: mientras viva, zas.exe no se puede reemplazar.
      System::Call 'user32::GetWindowThreadProcessId(p r0, *i .r2)'
      System::Call 'kernel32::OpenProcess(i ${SYNCHRONIZE}, i 0, i r2) p .r3'
      System::Call 'user32::PostMessage(p r0, i ${WM_CLOSE}, p 0, p 0)'
      System::Call 'kernel32::WaitForSingleObject(p r3, i 1500)'
      System::Call 'kernel32::CloseHandle(p r3)'
      Sleep 50
    ${Next}
    ${If} $0 P<> 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(T_NO_CIERRA)" /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
!macroend

; --- Instalar ------------------------------------------------------------------------------------

Section "Zas" S_ZAS
  SectionIn RO
  !insertmacro CERRAR_ZAS
  SetOutPath "$INSTDIR"
  File "..\dist\zas.exe"
  File "..\dist\LICENCIAS.txt"
  File "..\LICENSE"
  SetOutPath "$INSTDIR\extensions"
  File "..\dist\extensions\BandiView.exe"
  File "..\dist\extensions\extensions.md"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Zas.lnk" "$INSTDIR\zas.exe"

  !insertmacro POR_EXTENSION REGISTRAR
  WriteRegStr HKCU "${CLASES}\Applications\zas.exe" "FriendlyAppName" "Zas"
  WriteRegStr HKCU "${CLASES}\Applications\zas.exe\shell\open\command" "" '"$INSTDIR\zas.exe" "%1"'
  WriteRegStr HKCU "Software\Zas" "Carpeta" "$INSTDIR"
  WriteRegStr HKCU "Software\Zas\Capabilities" "ApplicationName" "Zas"
  WriteRegStr HKCU "Software\Zas\Capabilities" "ApplicationDescription" "$(T_DESCRIPCION)"
  WriteRegStr HKCU "Software\Zas\Capabilities" "ApplicationIcon" "$INSTDIR\zas.exe,0"
  WriteRegStr HKCU "Software\RegisteredApplications" "Zas" "Software\Zas\Capabilities"
  WriteRegStr HKCU "${RUTAS}" "" "$INSTDIR\zas.exe"

  WriteRegStr HKCU "${DESINSTALAR}" "DisplayName" "Zas"
  WriteRegStr HKCU "${DESINSTALAR}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${DESINSTALAR}" "Publisher" "NiButCrazy"
  WriteRegStr HKCU "${DESINSTALAR}" "URLInfoAbout" "https://github.com/NiButCrazy/zas-plus"
  WriteRegStr HKCU "${DESINSTALAR}" "URLUpdateInfo" "https://github.com/NiButCrazy/zas-plus/releases/latest"
  WriteRegStr HKCU "${DESINSTALAR}" "DisplayIcon" "$INSTDIR\zas.exe,0"
  WriteRegStr HKCU "${DESINSTALAR}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${DESINSTALAR}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${DESINSTALAR}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${DESINSTALAR}" "NoModify" 1
  WriteRegDWORD HKCU "${DESINSTALAR}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${DESINSTALAR}" "EstimatedSize" $0

  WriteRegDWORD HKCU "Software\Zas" "EfectoApertura" 0
  !insertmacro ADD_TO_USER_PATH
  !insertmacro AVISAR_AL_EXPLORADOR
SectionEnd

; 安装完成后立即预热一次，让系统提前完成可执行文件扫描。
Section "-PrepareFirstPhoto"
  Exec '"$INSTDIR\zas.exe" --preparar'
SectionEnd

Section /o "$(T_EFECTO)" S_EFECTO
  WriteRegDWORD HKCU "Software\Zas" "EfectoApertura" 1
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${S_ZAS} "$(T_QUE_ES_ZAS)"
  !insertmacro MUI_DESCRIPTION_TEXT ${S_EFECTO} "$(T_QUE_ES_EFECTO)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "$(T_SISTEMA)" /SD IDOK
    Abort
  ${EndIf}
  ; Al actualizar se respeta lo que ya estaba elegido.
  ReadRegDWORD $0 HKCU "Software\Zas" "EfectoApertura"
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/EFECTO=" $2
  ${IfNot} ${Errors}
    StrCpy $0 $2
  ${EndIf}
  ${If} $0 == 1
    !insertmacro SelectSection ${S_EFECTO}
  ${EndIf}
FunctionEnd

; Windows 11 puede abrir la página de Zas; Windows 10, la general de aplicaciones predeterminadas.
Function ElegirPredeterminado
  ReadRegStr $0 HKLM "Software\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  ${If} $0 >= 22000
    ExecShell "open" "ms-settings:defaultapps?registeredAppUser=Zas"
  ${Else}
    ExecShell "open" "ms-settings:defaultapps"
  ${EndIf}
FunctionEnd

; --- Desinstalar ---------------------------------------------------------------------------------

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Section "Uninstall"
  !insertmacro CERRAR_ZAS
  ; 若启用了“准备第一张照片”计划任务，卸载时按相同命名规则删除。
  StrCpy $0 0
  ReadRegDWORD $0 HKCU "Software\Zas" "PrepareFirstPhoto"
  ${If} $0 == 1
    ReadEnvStr $1 "USERNAME"
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /F /TN "Zas $1"'
    Pop $0
  ${EndIf}
  !insertmacro REMOVE_FROM_USER_PATH
  !insertmacro POR_EXTENSION OLVIDAR
  DeleteRegKey HKCU "${CLASES}\Applications\zas.exe"
  DeleteRegValue HKCU "Software\RegisteredApplications" "Zas"
  DeleteRegKey HKCU "Software\Zas"
  DeleteRegKey HKCU "${RUTAS}"
  DeleteRegKey HKCU "${DESINSTALAR}"
  Delete "$SMPROGRAMS\Zas.lnk"
  ; Archivo por archivo: nunca se borra una carpeta con cosas ajenas adentro.
  Delete "$INSTDIR\zas.exe"
  Delete "$INSTDIR\LICENCIAS.txt"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\extensions\BandiView.exe"
  Delete "$INSTDIR\extensions\extensions.md"
  RMDir "$INSTDIR\extensions"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  !insertmacro AVISAR_AL_EXPLORADOR
SectionEnd
