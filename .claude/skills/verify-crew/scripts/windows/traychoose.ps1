# Opens the shell's tray menu and clicks its first item (切换运行位置) with the real mouse.
param([string]$Proc = 'crew-desktop')
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public class TT {
  public delegate bool EnumProc(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);
  [DllImport("user32.dll")] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
}
"@
$pid0 = (Get-Process -Name $Proc | Select-Object -First 1).Id
$script:tray = [IntPtr]::Zero
$cb = [TT+EnumProc]{ param($h, $x) $wp = [uint32]0; [void][TT]::GetWindowThreadProcessId($h, [ref]$wp)
  if ($wp -eq $pid0) { $cs = New-Object Text.StringBuilder 256; [void][TT]::GetClassName($h, $cs, 256); if ($cs.ToString() -eq 'tray_icon_app') { $script:tray = $h } }
  return $true }
[void][TT]::EnumWindows($cb, [IntPtr]::Zero)
if ($script:tray -eq [IntPtr]::Zero) { "no tray"; exit 4 }
[void][TT]::PostMessage($script:tray, 6002, [IntPtr]::Zero, [IntPtr]0x205)
$m = [IntPtr]::Zero
for ($i = 0; $i -lt 100 -and $m -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 30; $m = [TT]::FindWindow('#32768', $null) }
if ($m -eq [IntPtr]::Zero) { "no menu"; exit 4 }
Start-Sleep -Milliseconds 200
# Real mouse click on the first item (switch run location): the menu is a TrackPopupMenu
# modal loop that ignored posted keys. Moves the cursor.
[void][TT]::SetProcessDPIAware()
# Two items stacked: the first one's centre is a quarter down the menu window.
$r = New-Object TT+RECT
[void][TT]::GetWindowRect($m, [ref]$r)
[void][TT]::SetCursorPos([int](($r.L + $r.R) / 2), [int]($r.T + ($r.B - $r.T) / 4))
Start-Sleep -Milliseconds 100
[TT]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [TT]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
"CLICKED item 0 at $($r.L),$($r.T)"
