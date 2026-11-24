param([string]$Title, [string]$Out, [switch]$Close, [string]$Proc = "crew-desktop", [int]$ClickX = -1, [int]$ClickY = -1)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class W {
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  public struct RECT { public int L, T, R, B; }
}
"@
[W]::SetProcessDPIAware() | Out-Null
$script:found = $null
$pids = @(Get-Process -Name $Proc -ErrorAction SilentlyContinue | ForEach-Object { [uint32]$_.Id })
$script:titles = New-Object System.Collections.ArrayList
$cb = [W+EnumProc]{ param($h, $p)
  if ([W]::IsWindowVisible($h)) { $sb = New-Object Text.StringBuilder 512; [void][W]::GetWindowText($h, $sb, 512)
    $t = $sb.ToString(); $wp = [uint32]0; [void][W]::GetWindowThreadProcessId($h, [ref]$wp)
    if ($pids -contains $wp) { $rr = New-Object W+RECT; [void][W]::GetWindowRect($h, [ref]$rr); [void]$script:titles.Add("$t pid=$wp rect=$($rr.L),$($rr.T),$($rr.R),$($rr.B)")
      if ($t -like $Title) { $script:found = $h } } }
  
  return $true }
[void][W]::EnumWindows($cb, [IntPtr]::Zero)
$script:titles | ForEach-Object { "WIN: $_" }
$found = $script:found
if ($found -and $Out) {
  [W]::ShowWindow($found, 9) | Out-Null; [W]::BringWindowToTop($found) | Out-Null; [W]::SetForegroundWindow($found) | Out-Null; Start-Sleep -Milliseconds 900
  $r = New-Object W+RECT; [W]::GetWindowRect($found, [ref]$r) | Out-Null
  $bmp = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc(); [void][W]::PrintWindow($found, $dc, 2); $g.ReleaseHdc($dc)
  $bmp.Save($Out); Write-Output "SAVED $Out"
}
if ($found -and $ClickX -ge 0) {
  [W]::ShowWindow($found, 9) | Out-Null; [W]::SetForegroundWindow($found) | Out-Null; Start-Sleep -Milliseconds 300
  if ([W]::GetForegroundWindow() -ne $found) { Write-Output "NOT-FOREGROUND, no click"; exit 4 }
  $r = New-Object W+RECT; [W]::GetWindowRect($found, [ref]$r) | Out-Null
  [W]::SetCursorPos($r.L + $ClickX, $r.T + $ClickY) | Out-Null
  [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Write-Output "CLICKED"
}
if ($found -and $Close) { [void][W]::PostMessage($found, 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Write-Output "CLOSED" }
