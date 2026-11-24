Get-CimInstance Win32_Process | Where-Object {
  $_.Name -in 'crew-desktop.exe', 'crew.exe' -or ($_.Name -eq 'wsl.exe' -and $_.CommandLine -like '* serve --port 0*') -or ($_.Name -eq 'wsl.exe' -and $_.CommandLine -like '*crew-probe*')
} | ForEach-Object { "{0} pid={1} ppid={2} {3}" -f $_.Name, $_.ProcessId, $_.ParentProcessId, $_.CommandLine }
"--end--"
