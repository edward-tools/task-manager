# 長時間開著（真資料），每 30 秒記一次私有記憶體、控制代碼、執行緒、GDI，並輪流換頁。
# 用法：pwsh tools/soak.ps1 [-Minutes 35]；紀錄在 target/soak/soak.csv。
# 執行檔先複製到 target/soak，跑的時候還能重新建置。只操作自己開的那個行程。
param([int]$Minutes = 35)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$folder = Join-Path $root 'target\soak'
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item (Join-Path $root 'target\release\tm.exe') (Join-Path $folder 'tm.exe') -Force
. (Join-Path $PSScriptRoot 'window.ps1')
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Gui { [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags); }
"@

$config = Join-Path $folder 'config'
if (Test-Path $config) { Remove-Item -Recurse -Force $config }
$csv = Join-Path $folder 'soak.csv'
'seconds,page,private_mb,handles,threads,gdi' | Set-Content $csv

# 左側導覽列每一頁的邏輯座標（y）。
# 歷程頁不走：打開它會向系統的數據使用量服務查詢，量測時不打擾它。
$pages = [ordered]@{ processes = 89; performance = 127; startup = 202; users = 240
    details = 277; services = 315; connections = 353; ai = 391 }
$names = @($pages.Keys)

$process = Start-Process (Join-Path $folder 'tm.exe') `
    -ArgumentList '--light', '--no-activate', '--page', 'processes', '--config-dir', "`"$config`"" -PassThru
try {
    $window = Wait-Window $process
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $tick = 0
    while ($clock.Elapsed.TotalMinutes -lt $Minutes) {
        Start-Sleep -Seconds 30
        $tick++
        $process.Refresh()
        if ($process.HasExited) { throw '程式自己結束了' }
        # 每一分鐘換一頁。
        $page = $names[[int][Math]::Floor($tick / 2) % $names.Count]
        '{0:N0},{1},{2},{3},{4},{5}' -f $clock.Elapsed.TotalSeconds, $names[[int][Math]::Floor(($tick - 1) / 2) % $names.Count],
            ($process.PrivateMemorySize64 / 1MB).ToString('F1'), $process.HandleCount, $process.Threads.Count,
            [Gui]::GetGuiResources($process.Handle, 0) | Add-Content $csv
        if ($tick % 2 -eq 0) { Send-Click $window 90 $pages[$page] }
    }
} finally {
    Close-Own $process
}
Get-Content $csv
