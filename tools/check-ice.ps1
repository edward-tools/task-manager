# Runs the Windows SDK ICE checks (darice.cub) against MSI files. ASCII only.
#
#   tools\check-ice.ps1 -Msi a.msi,b.msi
#
# Unpacks MsiVal2 with "msiexec /a" (nothing is installed or registered) and runs the ICE
# actions through msi.dll on a temporary copy of each package.
# Exit code: 0 = no errors or failures, 1 = at least one.
param(
    [Parameter(Mandatory = $true)][string[]]$Msi,
    [string]$WorkDir
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $WorkDir) { $WorkDir = Join-Path $root 'target\ice-work' }
New-Item -ItemType Directory -Force $WorkDir | Out-Null

$cub = Get-ChildItem -Path $WorkDir -Recurse -Filter darice.cub -ErrorAction SilentlyContinue |
    Select-Object -First 1
if (-not $cub) {
    $package = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x86\MsiVal2-x86_en-us.msi' |
        Sort-Object FullName | Select-Object -Last 1
    if (-not $package) { throw 'MsiVal2-x86_en-us.msi not found in the Windows SDK' }
    $target = Join-Path $WorkDir 'msival2'
    $run = Start-Process msiexec.exe -Wait -PassThru -ArgumentList "/a `"$($package.FullName)`" TARGETDIR=`"$target`" /qn"
    if ($run.ExitCode -ne 0) { throw "msiexec /a failed: $($run.ExitCode)" }
    $cub = Get-ChildItem -Path $target -Recurse -Filter darice.cub | Select-Object -First 1
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class Ice
{
    public delegate int Handler(IntPtr context, uint type, [MarshalAs(UnmanagedType.LPWStr)] string message);

    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern uint MsiOpenDatabaseW(string path, IntPtr persist, out uint database);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern uint MsiDatabaseMergeW(uint database, uint merge, string errorTable);
    [DllImport("msi.dll")] static extern uint MsiDatabaseCommit(uint database);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern uint MsiDatabaseOpenViewW(uint database, string query, out uint view);
    [DllImport("msi.dll")] static extern uint MsiViewExecute(uint view, uint record);
    [DllImport("msi.dll")] static extern uint MsiViewFetch(uint view, out uint record);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern uint MsiRecordGetStringW(uint record, uint field, StringBuilder value, ref uint size);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern uint MsiOpenPackageExW(string path, uint options, out uint product);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern uint MsiDoActionW(uint install, string action);
    [DllImport("msi.dll", CharSet = CharSet.Unicode)] static extern IntPtr MsiSetExternalUIW(Handler handler, uint filter, IntPtr context);
    [DllImport("msi.dll")] static extern uint MsiSetInternalUI(uint level, IntPtr window);
    [DllImport("msi.dll")] static extern uint MsiCloseHandle(uint handle);

    static void Check(uint code, string what)
    {
        if (code != 0) throw new InvalidOperationException(what + " failed: " + code);
    }

    static string Text(uint record, uint field)
    {
        var buffer = new StringBuilder(1024);
        uint size = 1024;
        Check(MsiRecordGetStringW(record, field, buffer, ref size), "MsiRecordGetString");
        return buffer.ToString();
    }

    public static List<string> Run(string copy, string cub)
    {
        var messages = new List<string>();
        Handler handler = (context, type, message) =>
        {
            if (message != null && message.StartsWith("ICE")) messages.Add(message);
            return 1;
        };
        MsiSetInternalUI(2, IntPtr.Zero);
        MsiSetExternalUIW(handler, 0x0000000F, IntPtr.Zero);
        uint database, rules, view, record, session;
        // 1 = MSIDBOPEN_TRANSACT, 0 = MSIDBOPEN_READONLY
        Check(MsiOpenDatabaseW(copy, new IntPtr(1), out database), "open package");
        Check(MsiOpenDatabaseW(cub, IntPtr.Zero, out rules), "open cub");
        uint merged = MsiDatabaseMergeW(database, rules, "MergeConflicts");
        // 1627 = ERROR_FUNCTION_FAILED: rows present on both sides (kept from the package).
        if (merged != 0 && merged != 1627) throw new InvalidOperationException("merge failed: " + merged);
        Check(MsiDatabaseCommit(database), "commit");
        var actions = new List<string>();
        Check(MsiDatabaseOpenViewW(database, "SELECT `Action` FROM `_ICESequence` ORDER BY `Sequence`", out view), "open view");
        Check(MsiViewExecute(view, 0), "execute view");
        while (MsiViewFetch(view, out record) == 0)
        {
            actions.Add(Text(record, 1));
            MsiCloseHandle(record);
        }
        MsiCloseHandle(view);
        // Flags 0: ignoring machine state gives a restricted engine that refuses the ICE actions.
        Check(MsiOpenPackageExW("#" + database, 0, out session), "open session");
        foreach (var action in actions)
        {
            uint result = MsiDoActionW(session, action);
            if (result != 0) messages.Add(action + "\t0\tthe check itself could not run: " + result);
        }
        messages.Add("RAN\t" + actions.Count);
        MsiCloseHandle(session);
        MsiCloseHandle(rules);
        MsiCloseHandle(database);
        MsiSetExternalUIW(null, 0, IntPtr.Zero);
        GC.KeepAlive(handler);
        return messages;
    }
}
'@

$kinds = @{ '0' = 'FAILURE'; '1' = 'ERROR'; '2' = 'WARNING'; '3' = 'INFO' }
$bad = 0
$index = 0
# The only accepted finding: there is deliberately no FilesInUse dialog, so that upgrading by
# double-click while TM is open asks nothing (the executables are moved away first). Exact
# action and text; any other ICE20 message still fails.
$accepted = "Standard Dialog: 'FilesInUse' not found in Dialog table"
foreach ($path in $Msi) {
    $full = (Resolve-Path -LiteralPath $path).Path
    $index++
    $copy = Join-Path $WorkDir "check-$PID-$index.msi"
    Copy-Item -LiteralPath $full -Destination $copy -Force
    $messages = [Ice]::Run($copy, $cub.FullName)
    Write-Host "== $(Split-Path -Leaf $full)"
    $count = @{ FAILURE = 0; ERROR = 0; WARNING = 0; INFO = 0 }
    foreach ($message in $messages) {
        $parts = $message -split "`t"
        if ($parts[0] -eq 'RAN') { Write-Host "ICE actions run: $($parts[1])"; continue }
        $kind = $kinds[$parts[1]]
        if ($parts[0] -ceq 'ICE20' -and $kind -eq 'ERROR' -and $parts[2] -ceq $accepted) {
            Write-Host "ACCEPTED ICE20: $($parts[2])"
            continue
        }
        $count[$kind]++
        if ($kind -ne 'INFO') {
            $where = ($parts | Select-Object -Skip 4) -join ' '
            Write-Host "$kind $($parts[0]): $($parts[2]) [$where]"
        }
    }
    Write-Host "failures $($count.FAILURE), errors $($count.ERROR), warnings $($count.WARNING), info $($count.INFO)"
    $bad += $count.FAILURE + $count.ERROR
}
if ($bad -gt 0) { exit 1 }
exit 0
