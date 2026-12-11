# Opens the tracker's real tray menu the way a click on the icon does, reads
# what it shows, and optionally presses a key in it. Usage:
#   tray-menu.ps1            read the menu, then close it
#   tray-menu.ps1 -Key m     read the menu, then pick the item starting with "m"
#   -ProcessId 1234          the copy to use, when more than one is running (a test copy beside an installed one)
param([string]$Key = "", [int]$ProcessId = 0)

Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class U {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr m);
  [DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr m, uint id, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetSubMenu(IntPtr m, int pos);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetMenuStringW(IntPtr m, uint id, StringBuilder s, int max, uint flags);
}
"@

function Read-Menu($menu, $indent = "") {
  for ($i = 0; $i -lt [U]::GetMenuItemCount($menu); $i++) {
    $state = [U]::GetMenuState($menu, $i, 0x400)
    $sb = New-Object System.Text.StringBuilder 200
    [void][U]::GetMenuStringW($menu, $i, $sb, 200, 0x400)
    if ($state -band 0x800) { "$indent  --------"; continue }
    $mark = if ($state -band 0x8) { "[x]" } elseif ($state -band 0x1) { " . " } else { "[ ]" }
    "$indent$mark $sb"
    if ($state -band 0x10) { Read-Menu ([U]::GetSubMenu($menu, $i)) "$indent      " }
  }
}

$tracker = [IntPtr]::Zero; $trackerPid = 0; $count = 0
$h = [IntPtr]::Zero
while (($h = [U]::FindWindowExW([IntPtr]::Zero, $h, "ima-tracker", [NullString]::Value)) -ne [IntPtr]::Zero) {
  $p = 0; [void][U]::GetWindowThreadProcessId($h, [ref]$p); $count++
  if ($ProcessId -eq 0 -or $p -eq $ProcessId) { $tracker = $h; $trackerPid = $p }
}
if ($tracker -eq [IntPtr]::Zero) { "tracker window not found"; exit 1 }
if ($ProcessId -eq 0 -and $count -gt 1) { "$count copies of ima are running; say which with -ProcessId"; exit 1 }

# WM_APP+1 with WM_RBUTTONUP is exactly what the shell sends on a right click.
[void][U]::PostMessageW($tracker, 0x8001, [IntPtr]::Zero, [IntPtr]0x0205)

$popup = [IntPtr]::Zero
foreach ($try in 1..40) {
  Start-Sleep -Milliseconds 25
  $h = [IntPtr]::Zero
  while (($h = [U]::FindWindowExW([IntPtr]::Zero, $h, "#32768", [NullString]::Value)) -ne [IntPtr]::Zero) {
    $p = 0; [void][U]::GetWindowThreadProcessId($h, [ref]$p)
    if ($p -eq $trackerPid) { $popup = $h; break }
  }
  if ($popup -ne [IntPtr]::Zero) { break }
}
if ($popup -eq [IntPtr]::Zero) { "the menu did not open"; exit 1 }

Read-Menu ([U]::SendMessageW($popup, 0x01E1, [IntPtr]::Zero, [IntPtr]::Zero))

if ($Key) { [void][U]::PostMessageW($tracker, 0x0102, [IntPtr][int][char]$Key, [IntPtr]::Zero); "pressed '$Key'" }
else { [void][U]::PostMessageW($tracker, 0x001F, [IntPtr]::Zero, [IntPtr]::Zero) }
