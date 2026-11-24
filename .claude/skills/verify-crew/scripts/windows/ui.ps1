param([string]$Name, [string]$Proc = 'crew-desktop', [switch]$List)
$Name = [regex]::Unescape($Name)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$pid0 = (Get-Process -Name $Proc | Select-Object -First 1).Id
$cond = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, $pid0)
$win = $A::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children, $cond)
if (-not $win) { "no window"; exit 4 }
$all = $win.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
if ($List) { foreach ($e in $all) { $c = $e.Current; if ($c.Name) { "{0} | {1}" -f $c.ControlType.ProgrammaticName, $c.Name } }; exit 0 }
foreach ($e in $all) {
  $c = $e.Current
  if ($c.Name -eq $Name -and $c.ControlType -eq [System.Windows.Automation.ControlType]::Button) {
    $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); "INVOKED $Name"; exit 0 }
}
"not found: $Name"; exit 5
