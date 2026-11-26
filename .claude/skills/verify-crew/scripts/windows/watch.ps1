param([string]$Tag, [string]$Mode = 'native', [int]$Seconds = 12, [string]$Exe = '', [string]$Args1 = '', [string]$ShotAt = '')
# Launches crew-desktop and polls its top-level windows every ~15 ms; logs every change of
# (hwnd, visible, title, class) with ms since launch. Output: $T\watch-$Tag.txt
$T = "$env:TEMP\crew-accept"
if ($Exe -eq '') { $Exe = "$T\app\crew-desktop.exe" }
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class WW {
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct RECT { public int L, T, R, B; }
}
"@
Add-Type -AssemblyName System.Drawing
[void][WW]::SetProcessDPIAware()
$shots = New-Object Collections.ArrayList; $ShotAt.Split(',') | Where-Object { $_ -ne '' } | ForEach-Object { [void]$shots.Add([int]$_) }
if ($Mode -eq 'wsl') { $env:CREW_HOME = '/tmp/crew-accept-wslhome'; $env:WSLENV = 'CREW_HOME/u' } else { $env:CREW_HOME = "$T\crewhome" }
$sw = [Diagnostics.Stopwatch]::StartNew()
$psi = New-Object Diagnostics.ProcessStartInfo $Exe
$psi.WorkingDirectory = $T; $psi.UseShellExecute = $false; $psi.RedirectStandardError = $true
if ($Args1 -ne '') { $psi.Arguments = $Args1 }
$p = [Diagnostics.Process]::Start($psi)
$errTask = $p.StandardError.ReadToEndAsync()
$log = New-Object Collections.ArrayList
[void]$log.Add("launch pid=$($p.Id) exe=$Exe mode=$Mode")
$state = @{}
$script:seen = $null
$cb = [WW+EnumProc]{ param($h, $x)
  $wp = [uint32]0; [void][WW]::GetWindowThreadProcessId($h, [ref]$wp)
  if ($wp -eq $p.Id) {
    $sb = New-Object Text.StringBuilder 256; [void][WW]::GetWindowText($h, $sb, 256)
    $cs = New-Object Text.StringBuilder 256; [void][WW]::GetClassName($h, $cs, 256)
    $script:seen[$h.ToInt64()] = "visible=$([WW]::IsWindowVisible($h)) title='$($sb.ToString())' class=$($cs.ToString())"
  }
  return $true }
while ($sw.ElapsedMilliseconds -lt $Seconds * 1000 -and -not $p.HasExited) {
  $script:seen = @{}
  [void][WW]::EnumWindows($cb, [IntPtr]::Zero)
  $ms = $sw.ElapsedMilliseconds
  foreach ($k in $script:seen.Keys) { if ($state[$k] -ne $script:seen[$k]) { [void]$log.Add("$ms ms hwnd=$k " + $script:seen[$k]); $state[$k] = $script:seen[$k] } }
  foreach ($k in @($state.Keys)) { if (-not $script:seen.ContainsKey($k)) { [void]$log.Add("$ms ms hwnd=$k destroyed"); $state.Remove($k) } }
  if ($shots.Count -gt 0 -and $ms -ge $shots[0]) {
    $at = $shots[0]; $shots.RemoveAt(0)
    foreach ($k in @($state.Keys)) { if ($state[$k] -like 'visible=True*class=Tauri Window') {
      $h = [IntPtr]$k; $r = New-Object WW+RECT; [void][WW]::GetWindowRect($h, [ref]$r)
      $bmp = New-Object Drawing.Bitmap ([Math]::Max(1, $r.R - $r.L)), ([Math]::Max(1, $r.B - $r.T))
      $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc(); [void][WW]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc)
      $f = "$T\shot-$Tag-$at-$k.png"; $bmp.Save($f); [void]$log.Add("$($sw.ElapsedMilliseconds) ms SHOT $f") } }
  }
  Start-Sleep -Milliseconds 15
}
[void]$log.Add("end at $($sw.ElapsedMilliseconds) ms exited=$($p.HasExited)")
if (-not $p.HasExited) { & taskkill.exe /PID $p.Id /T /F | Out-Null }
[void]$p.WaitForExit(5000)
$errTask.Result | Set-Content "$T\err-$Tag.txt" -Encoding UTF8
$log | Set-Content "$T\watch-$Tag.txt" -Encoding UTF8
$log
"pid=$($p.Id)"
