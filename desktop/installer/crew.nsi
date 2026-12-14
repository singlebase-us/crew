; crew 桌面外壳的 Windows 安装包（PLAN §4.12「安装包」）。
; 由 scripts/desktop-installer.sh 调用，不单独使用：
;   makensis -INPUTCHARSET UTF8 -DVERSION=<x.y.z> -DSRCDIR=<产物目录> -DOUTFILE=<setup.exe> -DICON=<icon.ico> crew.nsi
; 按用户安装，不要管理员权限；卸载不删外壳配置和 ~/.crew（用户数据）。

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!ifndef VERSION | SRCDIR | OUTFILE | ICON
  !error "缺少 -DVERSION / -DSRCDIR / -DOUTFILE / -DICON；请用 make desktop-installer 构建"
!endif

!define APPID "dev.herdrcrew.desktop"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPID}"
; WebView2 Evergreen 运行时在 EdgeUpdate 下的产品 GUID。
!define WEBVIEW2 "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "crew"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\crew"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=2052 "ProductName" "crew"
VIAddVersionKey /LANG=2052 "FileDescription" "crew 桌面外壳安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "MIT"

!include "MUI2.nsh"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\crew-desktop.exe"
!define MUI_FINISHPAGE_RUN_TEXT "打开 crew"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

; 正在运行的 exe 不能以写方式打开；用这一点判断 crew 是否还开着，
; 不替用户结束进程。静默模式下直接失败退出。
; 结果记在 $1：IfErrors / ${Errors} 测试时会清掉错误标志，不能测两次。
!macro RefuseIfRunning FILE
  ${Do}
    StrCpy $1 ""
    ${If} ${FileExists} "$INSTDIR\${FILE}"
      ClearErrors
      FileOpen $0 "$INSTDIR\${FILE}" a
      ${If} ${Errors}
        StrCpy $1 "busy"
      ${Else}
        FileClose $0
      ${EndIf}
    ${EndIf}
    ${If} $1 == ""
      ${Break}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "crew 正在运行（$INSTDIR\${FILE}）。$\n请先从托盘菜单「退出」crew，再点「重试」。" /SD IDCANCEL IDRETRY +2
      Abort "crew 正在运行，已取消"
  ${Loop}
!macroend

!include "LogicLib.nsh"

Function .onInit
  ; WebView2：Windows 11 自带；没有就提示去装，安装照常继续（PLAN §4.12）。
  SetRegView 64
  ReadRegStr $1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${If} $1 == ""
  ${OrIf} $1 == "0.0.0.0"
    ReadRegStr $1 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${EndIf}
  ${If} $1 == ""
  ${OrIf} $1 == "0.0.0.0"
    ReadRegStr $1 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${EndIf}
  SetRegView lastused
  ${If} $1 == ""
  ${OrIf} $1 == "0.0.0.0"
    MessageBox MB_OK|MB_ICONINFORMATION "没有检测到 Microsoft Edge WebView2 运行时，crew 的窗口需要它。$\n安装完成后请到 https://developer.microsoft.com/microsoft-edge/webview2/ 下载「常青版引导程序」安装。" /SD IDOK
  ${EndIf}
FunctionEnd

Section "crew"
  !insertmacro RefuseIfRunning "crew-desktop.exe"
  !insertmacro RefuseIfRunning "crew.exe"
  SetOutPath "$INSTDIR"
  File "${SRCDIR}\crew-desktop.exe"
  File "${SRCDIR}\crew.exe"
  File "${SRCDIR}\WebView2Loader.dll"
  ; 许可证文件由 release.sh 放进 stage（ADR 0012 §3.2）；本地 make desktop-installer 的 stage 里可能没有，缺了就跳过。
  !if /FileExists "${SRCDIR}\LICENSE"
    File "${SRCDIR}\LICENSE"
  !endif
  !if /FileExists "${SRCDIR}\THIRD-PARTY-LICENSES.txt"
    File "${SRCDIR}\THIRD-PARTY-LICENSES.txt"
  !endif
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\crew.lnk" "$INSTDIR\crew-desktop.exe"

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "crew"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "crew-rs"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\crew-desktop.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  !insertmacro RefuseIfRunning "crew-desktop.exe"
  !insertmacro RefuseIfRunning "crew.exe"
  Delete "$INSTDIR\crew-desktop.exe"
  Delete "$INSTDIR\crew.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.txt"
  ; install.ps1 在更新时把载荷文件（exe 与 dll）改名成 <名>.<旧版本>.old（ADR 0012 §3.5），否则下面的 RMDir 删不掉目录。
  Delete "$INSTDIR\*.*.old"
  Delete "$INSTDIR\uninstall.exe"
  ; 只删空目录：用户放进去的别的文件不动。
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\crew.lnk"
  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd
