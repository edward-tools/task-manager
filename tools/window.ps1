# 截圖與量測共用：只操作自己開的那個行程的視窗，不送系統層的滑鼠鍵盤。
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Win {
  [StructLayout(LayoutKind.Sequential)] public struct R { public int L,T,Rt,B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll", EntryPoint="PostMessageW")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int how);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
}
"@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr](-4))

function Wait-Window($process) {
    foreach ($i in 1..100) {
        $process.Refresh()
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) {
            # 壓到最下面（不啟用），不擋住使用者正在用的畫面。PrintWindow 照樣截得到。
            [void][Win]::SetWindowPos($process.MainWindowHandle, [IntPtr]1, 0, 0, 0, 0, 0x13)
            return $process.MainWindowHandle
        }
        Start-Sleep -Milliseconds 100
    }
    throw "pid $($process.Id) 沒有開出視窗"
}

function Set-WindowSize($window, [int]$width, [int]$height) {
    $scale = [Win]::GetDpiForWindow($window) / 96.0
    # SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
    [void][Win]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, [int]($width * $scale), [int]($height * $scale), 0x16)
}

function Get-At($window, [double]$x, [double]$y) {
    $scale = [Win]::GetDpiForWindow($window) / 96.0
    [IntPtr]([long]([int]($x * $scale)) -bor ([long][int]($y * $scale) -shl 16))
}

function Send-Hover($window, [double]$x, [double]$y) {
    [void][Win]::PostMessage($window, 0x200, [IntPtr]0, (Get-At $window $x $y))
    Start-Sleep -Milliseconds 400
}

function Send-Click($window, [double]$x, [double]$y, [switch]$Right) {
    $at = Get-At $window $x $y
    $down, $up, $button = if ($Right) { 0x204, 0x205, 2 } else { 0x201, 0x202, 1 }
    [void][Win]::PostMessage($window, 0x200, [IntPtr]0, $at)
    Start-Sleep -Milliseconds 150
    [void][Win]::PostMessage($window, $down, [IntPtr]$button, $at)
    [void][Win]::PostMessage($window, $up, [IntPtr]0, $at)
    Start-Sleep -Milliseconds 500
}

# WM_CHAR：打字只送給這個視窗。
function Send-Text($window, [string]$text) {
    foreach ($c in $text.ToCharArray()) {
        [void][Win]::PostMessage($window, 0x102, [IntPtr][int]$c, [IntPtr]1)
        Start-Sleep -Milliseconds 30
    }
    Start-Sleep -Milliseconds 800
}

function Save-Window($window, [string]$path) {
    $r = New-Object Win+R
    [void][Win]::GetWindowRect($window, [ref]$r)
    $bitmap = New-Object System.Drawing.Bitmap ($r.Rt - $r.L), ($r.B - $r.T)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $dc = $graphics.GetHdc()
    $printed = [Win]::PrintWindow($window, $dc, 2)
    $graphics.ReleaseHdc($dc)
    $bitmap.Save($path)
    $graphics.Dispose(); $bitmap.Dispose()
    "$(Split-Path $path -Leaf): print=$printed size=$($r.Rt - $r.L)x$($r.B - $r.T) dpi=$([Win]::GetDpiForWindow($window))"
}

# 只關自己開的這個行程；關不掉時用確切的 PID 結束。
function Close-Own($process) {
    [void]$process.CloseMainWindow()
    if (-not $process.WaitForExit(3000)) { Stop-Process -Id $process.Id; "stopped pid $($process.Id)" }
}
