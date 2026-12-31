# Screenshots for the manual (docs). Demo data only; captures only the tm.exe it starts.
# Build the screenshot program first: python tools/manual-patched-exe.py
# (its windows open outside all screens, without a taskbar button or tray icon, and exit by
# themselves). One window at a time.
# Usage: pwsh tools/manual-shots.ps1 [-Lang zh|en] [name ...]  -> target/manual-shots/<lang>/<name>.png
# Coordinates are logical pixels in the client window. ASCII only.
# Per shot: page, steps, theme, width/height, extra (tm.exe arguments), history (true: fill the
# config folder with made-up long-term records first, see manual-history.py), settings
# (written as settings.json before the start), env (name, or name=value, of a variable to set),
# security (true: keep the security notices; otherwise TM_DEMO_SECURITY=none), book (written as
# security.json; "ago_min" in changes becomes at_ms), en (object with any of the above that
# replaces the value for -Lang en).
param([ValidateSet('zh', 'en')][string]$Lang = 'zh',
    [Parameter(ValueFromRemainingArguments)][string[]]$Only)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path $root 'target\manual-shots\tm-patched.exe'
if (-not (Test-Path $exe)) { throw 'run python tools/manual-patched-exe.py first' }
$out = Join-Path $root "target\manual-shots\$Lang"
New-Item -ItemType Directory -Force $out | Out-Null
. (Join-Path $PSScriptRoot 'window.ps1')
$env:FM_QUIET_WINDOW = '1'
$env:TM_LIFETIME = '150'

Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public class Own {
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] s);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] s);
  // Ctrl "held" only inside the input queue shared with our own window; the real keyboard
  // and the user's windows are not touched.
  public static void Ctrl(IntPtr window, bool down) {
    uint pid; uint thread = GetWindowThreadProcessId(window, out pid);
    uint me = GetCurrentThreadId();
    // Stay attached while held: detaching would drop the state again.
    if (down) AttachThreadInput(me, thread, true);
    var s = new byte[256]; GetKeyboardState(s);
    s[0x11] = s[0xA2] = down ? (byte)0x80 : (byte)0;
    SetKeyboardState(s);
    if (!down) AttachThreadInput(me, thread, false);
  }
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  public static IntPtr[] Windows(uint pid) {
    var found = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }
}
"@

$shots = Get-Content -Raw (Join-Path $PSScriptRoot 'manual-shots.json') | ConvertFrom-Json

foreach ($shot in $shots) {
    if ($Only -and $shot.name -notin $Only) { continue }
    $theme = if ($shot.theme) { $shot.theme } else { 'light' }
    if ($Lang -eq 'en' -and $shot.en) {
        foreach ($p in $shot.en.PSObject.Properties) { $shot | Add-Member -Force $p.Name $p.Value }
    }
    $config = Join-Path $root "target\testdata\manual\$Lang\$($shot.name)"
    if (Test-Path $config) { Remove-Item -Recurse -Force $config }
    if ($shot.history) {
        & python (Join-Path $PSScriptRoot 'manual-history.py') $config $Lang
        if ($LASTEXITCODE -ne 0) { throw 'manual-history.py failed' }
    }
    # The language row on the settings page shows the chosen language.
    New-Item -ItemType Directory -Force $config | Out-Null
    $settings = if ($shot.settings) { $shot.settings } else { [pscustomobject]@{} }
    if (-not $shot.ask) { $settings | Add-Member -Force language $(if ($Lang -eq 'zh') { 'Zh' } else { 'En' }) }
    $settings | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 (Join-Path $config 'settings.json')
    if ($shot.book) {
        $book = $shot.book | ConvertTo-Json -Depth 6 | ConvertFrom-Json
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        foreach ($c in $book.changes) { $c | Add-Member -Force at_ms ($now - [long]$c.ago_min * 60000); $c.PSObject.Properties.Remove('ago_min') }
        [IO.File]::WriteAllText((Join-Path $config 'security.json'), ($book | ConvertTo-Json -Depth 6))
    }
    $arguments = "--$theme", '--no-activate', '--lang', $Lang, '--page', $shot.page, '--config-dir', "`"$config`"", '--demo', '--prefill', '1800'
    if ($shot.extra) { $arguments += $shot.extra }
    # "env": a variable only the screenshot build reads (see manual-patched-exe.py).
    $variables = @{}
    if (-not $shot.security) { $variables['TM_DEMO_SECURITY'] = 'none' }
    if ($shot.env) { $name, $value = $shot.env -split '=', 2; $variables[$name] = if ($value) { $value } else { '1' } }
    foreach ($v in $variables.GetEnumerator()) { Set-Item "env:$($v.Key)" $v.Value }
    $process = Start-Process $exe -ArgumentList $arguments -PassThru
    foreach ($v in $variables.Keys) { Remove-Item "env:$v" }
    try {
        $window = Wait-Window $process
        # Always the same size: the menu positions below depend on it.
        $w = if ($shot.width) { $shot.width } else { 1294 }
        $h = if ($shot.height) { $shot.height } else { 807 }
        # SWP_NOSENDCHANGING (0x400): a screen smaller than the window must not clip it.
        $s = [Win]::GetDpiForWindow($window) / 96.0
        [void][Win]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, [int]($w * $s), [int]($h * $s), 0x416)
        Start-Sleep -Seconds 3
        foreach ($step in $shot.steps) {
            switch ($step[0]) {
                'click' { Send-Click $window $step[1] $step[2] }
                'right' { Send-Click $window $step[1] $step[2] -Right }
                'hover' { Send-Hover $window $step[1] $step[2] }
                'type' { Send-Text $window $step[1] }
                'sleep' { Start-Sleep -Seconds $step[1] }
                'ctrl' {
                    [Own]::Ctrl($window, $true)
                    [void][Win]::PostMessage($window, 0x100, [IntPtr]0x11, [IntPtr]0x001D0001)
                    Start-Sleep -Seconds 2
                }
                'wheel' {
                    # WM_MOUSEWHEEL wants screen coordinates.
                    $r = New-Object Win+R
                    [void][Win]::GetWindowRect($window, [ref]$r)
                    $scale = [Win]::GetDpiForWindow($window) / 96.0
                    $sx = $r.L + [int]($step[1] * $scale); $sy = $r.T + [int]($step[2] * $scale)
                    $at = [IntPtr]([long]($sx -band 0xFFFF) -bor ([long]($sy -band 0xFFFF) -shl 16))
                    [void][Win]::PostMessage($window, 0x20A, [IntPtr]([long]($step[3] * 120) -shl 16), $at)
                    Start-Sleep -Milliseconds 700
                }
                'other' {
                    # Switch to the second window of the same process (the mini window).
                    Start-Sleep -Seconds 2
                    $second = [Own]::Windows($process.Id) | Where-Object { $_ -ne $process.MainWindowHandle } | Select-Object -First 1
                    if (-not $second) { throw "$($shot.name): no second window" }
                    [void][Win]::SetWindowPos($second, [IntPtr]1, 0, 0, 0, 0, 0x13)
                    $window = $second
                    # The window was sized before it could redraw: nudge it so it lays out again.
                    $r = New-Object Win+R
                    [void][Win]::GetWindowRect($window, [ref]$r)
                    foreach ($d in 1, 0) {
                        [void][Win]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, $r.Rt - $r.L + $d, $r.B - $r.T, 0x16)
                        Start-Sleep -Seconds 1
                    }
                }
            }
        }
        Start-Sleep -Milliseconds 800
        Save-Window $window (Join-Path $out "$($shot.name).png")
        # Crops and marks assume 125% (120 dpi). Scale down when the screen used another one.
        $dpi = [Win]::GetDpiForWindow($window)
        if ($dpi -ne 120) {
            $png = Join-Path $out "$($shot.name).png"
            $full = [System.Drawing.Image]::FromFile($png)
            $w = [int][Math]::Round($full.Width * 120 / $dpi); $h = [int][Math]::Round($full.Height * 120 / $dpi)
            $small = New-Object System.Drawing.Bitmap $w, $h
            $g = [System.Drawing.Graphics]::FromImage($small)
            $g.InterpolationMode = 'HighQualityBicubic'; $g.PixelOffsetMode = 'HighQuality'
            $g.DrawImage($full, 0, 0, $w, $h)
            $g.Dispose(); $full.Dispose(); $small.Save($png); $small.Dispose()
            "$($shot.name): scaled from $dpi dpi to ${w}x$h"
        }
        if ($shot.steps | Where-Object { $_[0] -eq 'ctrl' }) { [Own]::Ctrl($window, $false) }
    } finally {
        Close-Own $process
    }
}
