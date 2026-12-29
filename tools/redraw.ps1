# 捲動與切頁的重畫時間（release、真資料）：組元件到畫完的毫秒，不含顯示卡送上螢幕。
# 只操作自己開的那個行程；訊息直接送給它的視窗，不動系統滑鼠。
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root 'target\release\tm.exe'
$folder = Join-Path $root 'target\testdata\redraw'
. (Join-Path $PSScriptRoot 'window.ps1')

# 左側導覽列每一頁的邏輯座標（y）。
# 歷程頁不走（y=164）：打開它會向系統的數據使用量服務查詢。
$navigation = 127, 277, 315, 353, 202, 240, 391, 89

function Read-Draws($stats) {
    # 每 5 次取樣寫一次，等下一次寫完。
    Start-Sleep -Seconds 7
    $line = (Get-Content $stats) | Where-Object { $_ -like 'draws=*' }
    @($line.Substring(6).Split(',') | ForEach-Object { [double]$_ })
}

function Show-Times([string]$name, $values) {
    $sorted = @($values | Sort-Object)
    $count = $sorted.Count
    '{0}：{1} 次，中位數 {2:N1} 毫秒、第 95 百分位 {3:N1}、最長 {4:N1}' -f $name, $count,
        $sorted[[int][Math]::Floor($count * 0.5)], $sorted[[int][Math]::Floor($count * 0.95)], $sorted[$count - 1]
}

function Measure-Actions([string]$name, [string]$page, [scriptblock]$actions) {
    $config = Join-Path $folder $name
    if (Test-Path $config) { Remove-Item -Recurse -Force $config }
    New-Item -ItemType Directory -Force $config | Out-Null
    $stats = Join-Path $config 'stats.txt'
    $process = Start-Process $exe -ArgumentList '--light', '--no-activate', '--page', $page,
        '--config-dir', "`"$config`"", '--stats', "`"$stats`"" -PassThru
    try {
        $window = Wait-Window $process
        Start-Sleep -Seconds 8
        $before = (Read-Draws $stats).Count
        & $actions $window
        $all = Read-Draws $stats
        Show-Times $name $all[$before..($all.Count - 1)]
    } finally {
        Close-Own $process
    }
}

$scroll = {
    param($window)
    $r = New-Object Win+R
    [void][Win]::GetWindowRect($window, [ref]$r)
    $at = [IntPtr]([long]($r.L + 1000) -bor ([long]($r.T + 700) -shl 16))
    [void][Win]::PostMessage($window, 0x200, [IntPtr]0, (Get-At $window 600 400))
    foreach ($i in 1..200) {
        # WM_MOUSEWHEEL：往下 100 格、再往上 100 格。
        $delta = if ($i -le 100) { -120 } else { 120 }
        [void][Win]::PostMessage($window, 0x20A, [IntPtr]([long]$delta -shl 16), $at)
        Start-Sleep -Milliseconds 40
    }
}

Measure-Actions 'scroll-processes' 'processes' $scroll
Measure-Actions 'scroll-details' 'details' $scroll
Measure-Actions 'switch-page' 'processes' {
    param($window)
    foreach ($round in 1..6) {
        foreach ($y in $navigation) {
            $at = Get-At $window 90 $y
            [void][Win]::PostMessage($window, 0x200, [IntPtr]0, $at)
            Start-Sleep -Milliseconds 100
            [void][Win]::PostMessage($window, 0x201, [IntPtr]1, $at)
            [void][Win]::PostMessage($window, 0x202, [IntPtr]0, $at)
            Start-Sleep -Milliseconds 300
        }
    }
}
