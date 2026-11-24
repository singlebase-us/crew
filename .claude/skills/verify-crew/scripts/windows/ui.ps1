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
  if (-not ($c.Name -eq $Name -and $c.ControlType -eq [System.Windows.Automation.ControlType]::Button)) { continue }
  # 普通按钮只有 InvokePattern；<summary>（「高级」这类折叠标题）在 UIA 里也是 Button，
  # 但只支持 ExpandCollapsePattern。硬用 GetCurrentPattern(Invoke) 会抛异常。
  $inv = $null
  if ($e.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$inv)) {
    $inv.Invoke(); "INVOKED $Name"; exit 0 }
  $exp = $null
  if ($e.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$exp)) {
    if ($exp.Current.ExpandCollapseState -eq [System.Windows.Automation.ExpandCollapseState]::Expanded) {
      $exp.Collapse(); "COLLAPSED $Name" } else { $exp.Expand(); "EXPANDED $Name" }
    exit 0 }
  "no InvokePattern / ExpandCollapsePattern on: $Name"; exit 6
}
"not found: $Name"; exit 5
