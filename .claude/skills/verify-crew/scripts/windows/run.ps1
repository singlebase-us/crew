param([string]$Tag, [string]$Mode = 'native')
$T = "$env:TEMP\crew-accept"
if ($Mode -eq 'wsl') {
  $env:CREW_HOME = '/tmp/crew-accept-wslhome'
  $env:WSLENV = 'CREW_HOME/u'
} else {
  $env:CREW_HOME = "$T\crewhome"
}
$p = Start-Process -FilePath "$T\app\crew-desktop.exe" -WorkingDirectory "$T" -PassThru -RedirectStandardError "$T\err-$Tag.txt"
"pid=$($p.Id)"
