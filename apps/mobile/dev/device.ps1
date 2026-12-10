# Helpers for checking the Android tracker on an emulator or a phone over adb.
# Dot-source it:  . .\dev\device.ps1
#
#   Tap-Label 'Music'        taps the control with that label or text
#   Show-Switches            prints every switch on screen and whether it is on
#   Get-Live you             prints what the backend says is live for a handle
#   Save-Screen out.png      saves a screenshot

$script:Adb = if ($env:ANDROID_HOME) { Join-Path $env:ANDROID_HOME 'platform-tools\adb.exe' } else { Join-Path $env:LOCALAPPDATA 'Android\Sdk\platform-tools\adb.exe' }
$script:Server = 'http://localhost:8787'

function Get-Screen {
  & $script:Adb shell uiautomator dump /sdcard/ui.xml 2>&1 | Out-Null
  [xml](& $script:Adb shell cat /sdcard/ui.xml)
}

function Find-Node([string]$Label) {
  # A row has both a text and a control with the same label: the control wins.
  (Get-Screen).SelectNodes('//node') | Where-Object { $_.'content-desc' -eq $Label -or $_.text -eq $Label } |
    Sort-Object { if ($_.class -eq 'android.widget.Switch') { 0 } elseif ($_.clickable -eq 'true') { 1 } else { 2 } } | Select-Object -First 1
}

function Tap-Label([string]$Label) {
  $node = Find-Node $Label
  if (-not $node) { throw "Nothing on screen is labelled '$Label'" }
  if ($node.bounds -notmatch '\[(\d+),(\d+)\]\[(\d+),(\d+)\]') { throw "No bounds for '$Label'" }
  $x = ([int]$Matches[1] + [int]$Matches[3]) / 2
  $y = ([int]$Matches[2] + [int]$Matches[4]) / 2
  & $script:Adb shell input tap $x $y
  Start-Sleep -Milliseconds 700
}

function Show-Switches {
  (Get-Screen).SelectNodes('//node[@class="android.widget.Switch"]') | ForEach-Object { '  {0}: {1}' -f $_.'content-desc', $(if ($_.checked -eq 'true') { 'on' } else { 'off' }) }
}

function Get-Live([string]$Handle) {
  $now = (Invoke-WebRequest "$script:Server/u/$Handle/now.json" -UseBasicParsing).Content | ConvertFrom-Json
  if (-not $now.activities) { return '  (nothing live)' }
  $now.activities | ForEach-Object { '  {0}: {1}{2}' -f $_.category, $_.name, $(if ($_.title) { " | $($_.title) | $($_.detail)" }) }
}

function Save-Screen([string]$Path) {
  & $script:Adb shell screencap -p /sdcard/screen.png
  & $script:Adb pull /sdcard/screen.png $Path 2>&1 | Out-Null
}

function Open-App([string]$Component) {
  & $script:Adb shell am start -n $Component 2>&1 | Out-Null
}
