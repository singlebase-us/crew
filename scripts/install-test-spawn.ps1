# Starts `powershell.exe -File <probe>` with CreateProcessW and the given creation flags, the way the
# crew app starts its installer (desktop/src/update.rs, SPAWN_FLAGS): zero stdio handles, flags verbatim, and
# waits for it. Used only by scripts/install-test-win.sh.
param([Parameter(Mandatory)][string]$Flags, [Parameter(Mandatory)][string]$Probe)
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Sp {
 [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct SI { public int cb; public string r; public string d; public string t; public int x,y,xs,ys,xc,yc,fa,flags; public short sw, r2; public IntPtr r3, i, o, e; }
 [StructLayout(LayoutKind.Sequential)] public struct PI { public IntPtr hp, ht; public int pid, tid; }
 [DllImport("kernel32.dll", SetLastError=true, CharSet=CharSet.Unicode)] public static extern bool CreateProcessW(string app, System.Text.StringBuilder cmd, IntPtr pa, IntPtr ta, bool inh, int flags, IntPtr env, string cwd, ref SI si, out PI pi);
 [DllImport("kernel32.dll")] public static extern uint WaitForSingleObject(IntPtr h, uint ms);
 public static int Run(string cmd, int flags) {
  var si = new SI(); si.cb = Marshal.SizeOf(si); si.flags = 0x100; // STARTF_USESTDHANDLES with zero handles (the shell passes NUL handles, which this does not reproduce)
  PI pi; if (!CreateProcessW(null, new System.Text.StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, true, flags, IntPtr.Zero, null, ref si, out pi)) return Marshal.GetLastWin32Error();
  WaitForSingleObject(pi.hp, 30000); return 0; } }
"@
$ps = Join-Path $env:SystemRoot "System32\WindowsPowerShell\v1.0\powershell.exe"
$err = [Sp]::Run("`"$ps`" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$Probe`"", [Convert]::ToInt32($Flags.Substring(2), 16))
if ($err) { Write-Error "CreateProcessW failed: $err"; exit 1 }
