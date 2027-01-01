# 每個主要畫面深淺色各一張（假資料）。只截自己開的 tm.exe（PrintWindow），截完就關。
# 用法：pwsh tools/shots.ps1 [名稱 ...]；PNG 在 target/shots。座標是邏輯像素。
# -Real：用這台的真資料（畫面上是使用者的資料，只留在 target/shots-real，不提交）。
param([switch]$Real, [Parameter(ValueFromRemainingArguments)][string[]]$Only)
$Themes = @('light', 'dark')

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root 'target\release\tm.exe'
$out = Join-Path $root $(if ($Real) { 'target\shots-real' } else { 'target\shots' })
New-Item -ItemType Directory -Force $out | Out-Null
. (Join-Path $PSScriptRoot 'window.ps1')

# 步驟：@('click',x,y) @('right',x,y) @('hover',x,y) @('sleep',秒)
$shots = @(
    @{ name = 'processes'; page = 'processes'; steps = @() }
    @{ name = 'processes-selected'; page = 'processes'; steps = @(,@('click', 420, 220)) }
    @{ name = 'processes-menu'; page = 'processes'; steps = @(@('right', 343, 252), @('hover', 420, 300)) }
    @{ name = 'processes-columns'; page = 'processes'; steps = @(,@('right', 620, 112)) }
    @{ name = 'processes-expanded'; page = 'processes'; steps = @(,@('click', 235, 188)) }
    @{ name = 'performance-cpu'; page = 'performance'; steps = @(,@('hover', 900, 420)) }
    # 切成每顆 CPU，關掉再開：截到的是重開後記住的樣子。
    @{ name = 'performance-cpu-logical'; page = 'performance'; reopen = $true
        steps = @(,@('click', 1199, 310)) }
    @{ name = 'performance-30min'; page = 'performance'; steps = @(@('click', 1122, 310), @('sleep', 1)) }
    @{ name = 'performance-memory'; page = 'performance'; steps = @(,@('click', 483, 146)) }
    @{ name = 'performance-disk'; page = 'performance'; steps = @(,@('click', 657, 146)) }
    @{ name = 'performance-network'; page = 'performance'; steps = @(,@('click', 1004, 146)) }
    @{ name = 'performance-gpu'; page = 'performance'; steps = @(,@('click', 310, 235)) }
    @{ name = 'performance-npu'; page = 'performance'; steps = @(,@('click', 483, 235)) }
    @{ name = 'network-table'; page = 'performance'; steps = @(@('click', 1004, 146), @('click', 1140, 69), @('sleep', 1)) }
    @{ name = 'history'; page = 'history'; steps = @() }
    @{ name = 'startup'; page = 'startup'; steps = @() }
    @{ name = 'users'; page = 'users'; steps = @() }
    @{ name = 'users-expanded'; page = 'users'; steps = @(,@('click', 235, 156)) }
    @{ name = 'details-grouped'; page = 'details'; steps = @() }
    @{ name = 'details-expanded'; page = 'details'; steps = @(,@('click', 235, 156)) }
    @{ name = 'services'; page = 'services'; steps = @() }
    @{ name = 'connections'; page = 'connections'; steps = @() }
    @{ name = 'ai'; page = 'ai'; steps = @() }
    @{ name = 'settings'; page = 'settings'; steps = @() }
    @{ name = 'low-memory'; page = 'processes'; extra = @('/lowmemory'); steps = @() }
    @{ name = 'narrow'; page = 'processes'; width = 800; height = 560; steps = @() }
    # 檢查用的畫面：寬 900、最大化、150% 縮放、不透明、高對比（只改本程式自己的旗標，不動系統設定）。
    @{ name = 'w900-processes'; page = 'processes'; width = 900; height = 700; steps = @() }
    @{ name = 'w900-performance'; page = 'performance'; width = 900; height = 700; steps = @() }
    @{ name = 'w900-settings'; page = 'settings'; width = 900; height = 700; steps = @() }
    @{ name = 'w900-startup'; page = 'startup'; width = 900; height = 700; steps = @() }
    @{ name = 'max-performance'; page = 'performance'; maximized = $true; steps = @() }
    @{ name = 'max-processes'; page = 'processes'; maximized = $true; steps = @() }
    @{ name = 'scale150-performance'; page = 'performance'; maximized = $true; dpi = 144; steps = @() }
    @{ name = 'scale150-processes'; page = 'processes'; maximized = $true; dpi = 144; steps = @() }
    @{ name = 'opaque-processes'; page = 'processes'; look = 'opaque'; steps = @() }
    @{ name = 'contrast-processes'; page = 'processes'; look = 'contrast'; steps = @(,@('click', 420, 220)) }
    @{ name = 'contrast-performance'; page = 'performance'; look = 'contrast'; steps = @() }
    @{ name = 'contrast-settings'; page = 'settings'; look = 'contrast'; steps = @() }
    @{ name = 'contrast-services'; page = 'services'; look = 'contrast'; steps = @() }
    @{ name = 'contrast-menu'; page = 'processes'; look = 'contrast'; steps = @(@('right', 343, 252), @('hover', 420, 300)) }
    # 動作的對話框與選單（假資料配假動作，按什麼都不會動到這台電腦）。
    @{ name = 'run-new'; page = 'processes'; steps = @(,@('click', 634, 69)) }
    @{ name = 'contrast-run-new'; page = 'processes'; look = 'contrast'; steps = @(,@('click', 634, 69)) }
    @{ name = 'details-menu'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'notepad'), @('click', 420, 156), @('right', 420, 156)) }
    @{ name = 'services-menu'; page = 'services'; steps = @(,@('right', 300, 348)) }
    @{ name = 'startup-menu'; page = 'startup'; steps = @(,@('right', 420, 197)) }
    @{ name = 'users-menu'; page = 'users'; steps = @(,@('right', 420, 156)) }
    @{ name = 'history-menu'; page = 'history'; steps = @(,@('right', 300, 197)) }
    @{ name = 'priority-menu'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'notepad'), @('click', 420, 156), @('right', 420, 156), @('click', 450, 306)) }
    @{ name = 'end-tree'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'notepad'), @('click', 420, 156), @('right', 420, 156), @('click', 450, 210)) }
    @{ name = 'affinity'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'notepad'), @('click', 420, 156), @('right', 420, 156), @('click', 450, 338)) }
    @{ name = 'wait-chain'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'notepad'), @('click', 420, 156), @('right', 420, 156), @('click', 450, 379)) }
    @{ name = 'efficiency-warning'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'notepad'), @('click', 420, 156), @('right', 420, 156), @('click', 450, 274)) }
    @{ name = 'critical-warning'; page = 'details'; steps = @(@('click', 670, 21), @('type', 'lsass'), @('right', 420, 188), @('click', 450, 210)) }
    @{ name = 'connect'; page = 'users'; steps = @(@('right', 420, 156), @('click', 450, 210)) }
    @{ name = 'logoff-warning'; page = 'users'; steps = @(@('right', 420, 156), @('click', 450, 274)) }
    @{ name = 'send-message'; page = 'users'; steps = @(@('right', 420, 156), @('click', 450, 306)) }
)

foreach ($shot in $shots) {
    if ($Only -and $shot.name -notin $Only) { continue }
    foreach ($theme in $Themes) {
        $config = Join-Path $root "target\testdata\shots\$($shot.name)-$theme"
        if (Test-Path $config) { Remove-Item -Recurse -Force $config }
        if ($shot.maximized) {
            New-Item -ItemType Directory -Force $config | Out-Null
            $place = @{ x = 100; y = 100; width = 1280; height = 800; maximized = $true }
            @{ window = $place } | ConvertTo-Json | Set-Content (Join-Path $config 'settings.json')
        }
        $env:TM_LOOK = $shot.look
        $arguments = "--$theme", '--no-activate', '--page', $shot.page, '--config-dir', "`"$config`""
        if (-not $Real) { $arguments += '--demo', '--prefill', '1800' }
        if ($shot.extra) { $arguments += $shot.extra }
        $process = Start-Process $exe -ArgumentList $arguments -PassThru
        try {
            $window = Wait-Window $process
            if ($shot.width) { Set-WindowSize $window $shot.width $shot.height }
            Start-Sleep -Seconds 3
            if ($shot.dpi) {
                # 只送給自己開的視窗：WM_DPICHANGED。最大化時程式照新 DPI 自己重擺。
                $both = [IntPtr]($shot.dpi -bor ($shot.dpi -shl 16))
                [void][Win]::PostMessage($window, 0x2E0, $both, [IntPtr]0)
                Start-Sleep -Seconds 2
            }
            foreach ($step in $shot.steps) {
                switch ($step[0]) {
                    'click' { Send-Click $window $step[1] $step[2] }
                    'right' { Send-Click $window $step[1] $step[2] -Right }
                    'hover' { Send-Hover $window $step[1] $step[2] }
                    'type' { Send-Text $window $step[1] }
                    'sleep' { Start-Sleep -Seconds $step[1] }
                }
            }
            if ($shot.reopen) {
                Start-Sleep -Milliseconds 500
                Close-Own $process
                $process = Start-Process $exe -ArgumentList $arguments -PassThru
                $window = Wait-Window $process
                Start-Sleep -Seconds 3
            }
            Start-Sleep -Milliseconds 800
            Save-Window $window (Join-Path $out "$($shot.name)-$theme.png")
        } finally {
            Close-Own $process
            $env:TM_LOOK = $null
        }
    }
}
