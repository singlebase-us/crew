$T = "$env:TEMP\crew-accept"
$p = Start-Process -FilePath "$T\app\uninstall.exe" -ArgumentList '/S' -Wait -PassThru
"uninstall exit=$($p.ExitCode)"
# NSIS 的卸载程序会把自己复制到临时目录再运行，主进程立刻返回；等它删完。
for ($i = 0; $i -lt 30 -and (Test-Path "$T\app"); $i++) { Start-Sleep -Milliseconds 500 }
"app dir exists: $(Test-Path "$T\app")"
"lnk exists: $(Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\crew.lnk")"
"reg exists: $(Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.herdrcrew.desktop')"
