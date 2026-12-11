# Drives ima's first-run window without a mouse, for checking it by script.
# It talks to the window's own controls with window messages, and can save a
# picture of that one window (never of the whole screen).
#
#   .\setup-window.ps1 -ProcessId 1234                       list what is in the window
#   .\setup-window.ps1 -ProcessId 1234 -Name aarin -Press "Start sharing"
#   .\setup-window.ps1 -ProcessId 1234 -Toggle "Music I am listening to"
#   .\setup-window.ps1 -ProcessId 1234 -Picture C:\temp\setup.png
param(
  [Parameter(Mandatory)][int]$ProcessId,
  [string]$Name,
  [string]$Code,
  [string[]]$Toggle = @(),
  [string]$Press,
  [string]$Picture,
  [int]$WaitMs = 0
)

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class ImaWin {
  public delegate bool EnumProc(IntPtr hwnd, IntPtr lparam);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr lparam);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint which);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr hwnd);
  [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr hwnd);
  [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] public static extern int GetStyle(IntPtr hwnd, int index);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wparam, StringBuilder lparam);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wparam, string lparam);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  public struct RECT { public int Left, Top, Right, Bottom; }

  public static string ClassOf(IntPtr hwnd) { var b = new StringBuilder(64); GetClassName(hwnd, b, 64); return b.ToString(); }
  public static string TextOf(IntPtr hwnd) { var b = new StringBuilder(512); SendMessage(hwnd, 0x000D, (IntPtr)512, b); return b.ToString(); }
  public static IntPtr Find(uint pid, string cls) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && ClassOf(h) == cls) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
  public static List<IntPtr> Children(IntPtr parent) {
    var list = new List<IntPtr>();
    for (var h = GetWindow(parent, 5); h != IntPtr.Zero; h = GetWindow(h, 2)) list.Add(h);
    return list;
  }
}
'@
[void][ImaWin]::SetProcessDPIAware()

$window = [IntPtr]::Zero
foreach ($i in 1..40) { $window = [ImaWin]::Find($ProcessId, 'ima-setup'); if ($window -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 250 }
if ($window -eq [IntPtr]::Zero) { 'no first-run window'; exit 1 }

function Parts {
  foreach ($h in [ImaWin]::Children($window)) {
    if (-not [ImaWin]::IsWindowVisible($h)) { continue }
    $class = [ImaWin]::ClassOf($h)
    $kind = switch ($class) { 'Static' { 'text' } 'Edit' { 'field' } default { if (([ImaWin]::GetStyle($h, -16) -band 0xF) -eq 3) { 'checkbox' } else { 'button' } } }
    [pscustomobject]@{ Hwnd = $h; Kind = $kind; Text = [ImaWin]::TextOf($h); Enabled = [ImaWin]::IsWindowEnabled($h) }
  }
}
function Part([string]$label) { Parts | Where-Object { $_.Text -eq $label -and $_.Kind -ne 'text' } | Select-Object -First 1 }
function Fields { Parts | Where-Object Kind -eq 'field' }

if ($PSBoundParameters.ContainsKey('Name')) { [void][ImaWin]::SendMessage((Fields | Select-Object -First 1).Hwnd, 0x000C, [IntPtr]::Zero, $Name) }
if ($PSBoundParameters.ContainsKey('Code')) { [void][ImaWin]::SendMessage((Fields | Select-Object -Skip 1 -First 1).Hwnd, 0x000C, [IntPtr]::Zero, $Code) }
foreach ($label in $Toggle) {
  $box = Part $label
  $on = [ImaWin]::SendMessage($box.Hwnd, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero) -eq [IntPtr]1
  [void][ImaWin]::SendMessage($box.Hwnd, 0x00F1, [IntPtr]$(if ($on) { 0 } else { 1 }), [IntPtr]::Zero)
}
if ($Press) {
  # What a click sends: the button's id to the window that owns it.
  $button = Part $Press
  if (-not $button) { "no button called '$Press'"; exit 1 }
  [void][ImaWin]::PostMessage($window, 0x0111, [IntPtr][ImaWin]::GetDlgCtrlID($button.Hwnd), $button.Hwnd)
}
if ($WaitMs) { Start-Sleep -Milliseconds $WaitMs }

if ([ImaWin]::Find($ProcessId, 'ima-setup') -eq [IntPtr]::Zero) { 'the window closed'; exit 0 }
foreach ($p in Parts) {
  $state = switch ($p.Kind) {
    'checkbox' { if ([ImaWin]::SendMessage($p.Hwnd, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero) -eq [IntPtr]1) { ' [on]' } else { ' [off]' } }
    default { '' }
  }
  '{0,-9} {1}{2}{3}' -f $p.Kind, $(if ($p.Kind -eq 'field') { "'$($p.Text)'" } else { $p.Text }), $state, $(if (-not $p.Enabled) { ' (disabled)' })
}

if ($Picture) {
  $r = New-Object ImaWin+RECT
  [void][ImaWin]::GetWindowRect($window, [ref]$r)
  $bitmap = New-Object System.Drawing.Bitmap ($r.Right - $r.Left), ($r.Bottom - $r.Top)
  $g = [System.Drawing.Graphics]::FromImage($bitmap)
  $dc = $g.GetHdc()
  # 2: what the window really shows, title bar included.
  [void][ImaWin]::PrintWindow($window, $dc, 2)
  $g.ReleaseHdc($dc)
  $g.Dispose()
  $bitmap.Save($Picture, [System.Drawing.Imaging.ImageFormat]::Png)
  $bitmap.Dispose()
  "saved $Picture"
}
