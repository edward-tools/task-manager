# Frames for the demo GIF. Demo data only, off-screen window (see manual-shots.ps1).
# Usage: python tools/manual-patched-exe.py, then
#   pwsh tools/manual-gif.ps1 -Lang zh|en ; python tools/manual-gif.py zh|en
# Coordinates are logical pixels in the client window. ASCII only.
param([ValidateSet('zh', 'en')][string]$Lang = 'zh')

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root 'target\manual-shots\tm-patched.exe'
if (-not (Test-Path $exe)) { throw 'run python tools/manual-patched-exe.py first' }
$out = Join-Path $root "target\gif\$Lang"
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null
. (Join-Path $PSScriptRoot 'window.ps1')
$env:FM_QUIET_WINDOW = '1'
$env:TM_LIFETIME = '120'

$config = Join-Path $root "target\testdata\gif\$Lang"
if (Test-Path $config) { Remove-Item -Recurse -Force $config }
& python (Join-Path $PSScriptRoot 'manual-history.py') $config $Lang
if ($LASTEXITCODE -ne 0) { throw 'manual-history.py failed' }
$name = if ($Lang -eq 'zh') { 'Zh' } else { 'En' }
Set-Content -Encoding ascii (Join-Path $config 'settings.json') "{`"language`":`"$name`"}"

# Where to click: CPU column header, Performance in the menu, "24 hours", a moment on the graph.
$spots = @{
    zh = @{ cpu = 626, 112; performance = 90, 132; day = 1036, 333; moment = 880, 450 }
    en = @{ cpu = 626, 112; performance = 90, 132; day = 1006, 333; moment = 880, 450 }
}[$Lang]

$frames = [System.Collections.Generic.List[object]]::new()
function Take([int]$ms, $pointer, [bool]$click = $false) {
    $file = 'f{0:d2}.png' -f $frames.Count
    Save-Window $window (Join-Path $out $file) | Out-Null
    $frames.Add(@{ file = $file; ms = $ms; pointer = $pointer; click = $click; dpi = [Win]::GetDpiForWindow($window) })
}

$process = Start-Process $exe -PassThru -ArgumentList '--light', '--no-activate', '--lang', $Lang, '--page', 'processes', '--config-dir', "`"$config`"", '--demo', '--prefill', '1800'
try {
    $window = Wait-Window $process
    $s = [Win]::GetDpiForWindow($window) / 96.0
    [void][Win]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, [int](1294 * $s), [int](807 * $s), 0x416)
    Start-Sleep -Seconds 3
    Take 1400 @(800, 520)
    Send-Click $window $spots.cpu[0] $spots.cpu[1]
    Start-Sleep -Milliseconds 500
    Take 2200 $spots.cpu $true
    Send-Click $window $spots.performance[0] $spots.performance[1]
    Start-Sleep -Seconds 1
    Take 1400 $spots.performance $true
    Send-Click $window $spots.day[0] $spots.day[1]
    Start-Sleep -Seconds 3
    Take 1800 $spots.day $true
    Send-Hover $window $spots.moment[0] $spots.moment[1]
    Take 700 $spots.moment
    Send-Click $window $spots.moment[0] $spots.moment[1]
    Start-Sleep -Seconds 1
    Take 4000 $spots.moment $true
} finally {
    Close-Own $process
}
ConvertTo-Json -InputObject $frames -Depth 4 | Set-Content -Encoding ascii (Join-Path $out 'frames.json')
"$($frames.Count) frames in $out"
