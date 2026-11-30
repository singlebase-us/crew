$T = "$env:TEMP\crew-accept"
# 安装包先拷到 $T（make desktop-installer 的产物在 cargo 的 target 目录下 installer/crew-<版本>-x64-setup.exe）。
$setup = Get-ChildItem "$T\crew-*-x64-setup.exe" | Select-Object -First 1
if (-not $setup) { "no setup in $T"; exit 4 }
$p = Start-Process -FilePath $setup.FullName -ArgumentList '/S', "/D=$T\app" -Wait -PassThru
"setup exit=$($p.ExitCode)"
Get-ChildItem "$T\app" | Format-Table Name, Length -AutoSize | Out-String
"lnk: $(Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\crew.lnk")"
$sh = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\crew.lnk"); "lnk target: $($sh.TargetPath)"
Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.herdrcrew.desktop' | Select-Object DisplayName, DisplayVersion, InstallLocation, UninstallString, QuietUninstallString | Format-List | Out-String
