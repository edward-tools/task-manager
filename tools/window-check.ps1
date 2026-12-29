# 視窗行為的實機檢查：位置記憶、最上層、最小化後隱藏與叫回。
# 只操作自己開的行程；視窗壓在最下面，最上層那一項開出來就立刻移到螢幕外。
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root 'target\release\tm.exe'
$folder = Join-Path $root 'target\testdata\window'
. (Join-Path $PSScriptRoot 'window.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Look {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", EntryPoint="GetWindowLongW")] public static extern int Style(IntPtr h, int index);
}
"@

function New-Config([string]$name, [string]$json) {
    $path = Join-Path $folder $name
    if (Test-Path $path) { Remove-Item -Recurse -Force $path }
    New-Item -ItemType Directory -Force $path | Out-Null
    Set-Content (Join-Path $path 'settings.json') $json
    $path
}

function Start-Tm([string]$config) {
    Start-Process $exe -ArgumentList '--demo', '--light', '--no-activate', '--config-dir', "`"$config`"" -PassThru
}

function Get-Place($window) {
    $r = New-Object Win+R
    [void][Win]::GetWindowRect($window, [ref]$r)
    "x=$($r.L) y=$($r.T) 寬=$($r.Rt - $r.L) 高=$($r.B - $r.T)"
}

# 位置記憶
$config = New-Config 'place' '{"window":{"x":60,"y":40,"width":900,"height":600}}'
$process = Start-Tm $config
try {
    $window = Wait-Window $process
    Start-Sleep -Seconds 2
    "DPI=$([Win]::GetDpiForWindow($window))"
    "照設定開：$(Get-Place $window)（設定是 60,40 900x600 邏輯像素）"
    [void][Win]::SetWindowPos($window, [IntPtr]::Zero, 200, 120, 1400, 900, 0x14)
    Start-Sleep -Seconds 2
    "移動後：$(Get-Place $window)"
    "存下的：$((Get-Content (Join-Path $config 'settings.json') -Raw | ConvertFrom-Json).window | ConvertTo-Json -Compress)"
} finally { Close-Own $process }
$process = Start-Tm $config
try {
    $window = Wait-Window $process
    Start-Sleep -Seconds 2
    "重開：$(Get-Place $window)"
} finally { Close-Own $process }

# 最上層
$config = New-Config 'top' '{"always_on_top":true,"window":{"x":0,"y":0,"width":640,"height":420}}'
$process = Start-Tm $config
try {
    foreach ($i in 1..200) {
        $process.Refresh()
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 50
    }
    $window = $process.MainWindowHandle
    [void][Win]::SetWindowPos($window, [IntPtr]::Zero, -30000, -30000, 0, 0, 0x15)
    Start-Sleep -Seconds 1
    "最上層旗標：$(([Look]::Style($window, -20) -band 0x8) -ne 0)"
} finally { Close-Own $process }

# 最小化後隱藏、再執行一次叫回來
$config = New-Config 'hide' '{"hide_when_minimized":true}'
$process = Start-Tm $config
$second = $null
try {
    $window = Wait-Window $process
    Start-Sleep -Seconds 2
    [void][Win]::PostMessage($window, 0x112, [IntPtr]0xF020, [IntPtr]0)
    Start-Sleep -Seconds 2
    "最小化後：看得到=$([Look]::IsWindowVisible($window)) 最小化=$([Win]::IsIconic($window))"
    $second = Start-Tm $config
    "第二次執行自己結束=$($second.WaitForExit(5000))"
    Start-Sleep -Seconds 1
    "叫回後：看得到=$([Look]::IsWindowVisible($window)) 最小化=$([Win]::IsIconic($window))"
    [void][Win]::SetWindowPos($window, [IntPtr]1, 0, 0, 0, 0, 0x13)
    Start-Sleep -Seconds 1
    Save-Window $window (Join-Path $root 'target\shots\restored.png')
} finally {
    Close-Own $process
    if ($second -and -not $second.HasExited) { Stop-Process -Id $second.Id }
}
