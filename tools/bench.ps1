# 量用量：預設真資料；-Demo 用 500 個假程序每秒全部更新，前景與最小化各量一段時間。
# CPU 是占全機百分比；記憶體是私有位元組。只操作自己開的那個行程。
# 用法：pwsh tools/bench.ps1 [-Seconds 60] [-Page processes]
param([int]$Seconds = 60, [string]$Page = 'processes', [switch]$Demo, [string]$Exe)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = if ($Exe) { $Exe } else { Join-Path $root 'target\release\tm.exe' }
$folder = Join-Path $root 'target\testdata\bench'
New-Item -ItemType Directory -Force $folder | Out-Null
$stats = Join-Path $folder "stats-$Page.txt"
. (Join-Path $PSScriptRoot 'window.ps1')

$cores = [Environment]::ProcessorCount

function Read-Stats {
    if (Test-Path $stats) { Get-Content $stats -TotalCount 1 } else { '' }
}

function Measure-Phase($process, [string]$name) {
    $process.Refresh()
    $from = $process.TotalProcessorTime.TotalSeconds
    $before = Read-Stats
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $peak = 0
    while ($clock.Elapsed.TotalSeconds -lt $Seconds) {
        Start-Sleep -Seconds 1
        $process.Refresh()
        $peak = [Math]::Max($peak, $process.PrivateMemorySize64)
    }
    $used = $process.TotalProcessorTime.TotalSeconds - $from
    $percent = $used / $clock.Elapsed.TotalSeconds / $cores * 100
    '{0} {1}: CPU {2:N3}%（{3:N2} 秒／{4:N0} 秒／{5} 緒） 私有記憶體最高 {6:N1} MB  [{7}] -> [{8}]' -f `
        $Page, $name, $percent, $used, $clock.Elapsed.TotalSeconds, $cores, ($peak / 1MB), $before, (Read-Stats)
}

$config = Join-Path $folder 'config'
if (Test-Path $config) { Remove-Item -Recurse -Force $config }
Remove-Item $stats -ErrorAction SilentlyContinue
$arguments = '--light', '--no-activate', '--page', $Page, '--config-dir', "`"$config`"", '--stats', "`"$stats`""
if ($Demo) { $arguments += '--demo', '--procs', '500' }
$process = Start-Process $exe -ArgumentList $arguments -PassThru
try {
    $window = Wait-Window $process
    Start-Sleep -Seconds 10
    Measure-Phase $process '前景'
    # WM_SYSCOMMAND / SC_MINIMIZE
    [void][Win]::PostMessage($window, 0x112, [IntPtr]0xF020, [IntPtr]0)
    Start-Sleep -Seconds 5
    "最小化：IsIconic=$([Win]::IsIconic($window))"
    Measure-Phase $process '最小化'
} finally {
    Close-Own $process
}
