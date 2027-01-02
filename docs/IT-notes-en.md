# Task Manager TM 1.5.1: notes for IT

Compiled from the program's source code and the import tables of the release executables.

## What it is

A task manager for Windows, developed independently (Rust, UI built with GPUI), x64. It shows processes and performance and an event timeline (read from the Windows event logs), alerts on serious events, saves incident snapshots, works with File Manager FM, gives security notices (read-only, notices only), ends processes, manages services and startup apps, and has a local connection for AI tools (off by default).

## What's new in 1.5.1

- Masking passwords before they are given to AI: the command after `cmd /c` or `/k`, PowerShell `-Command` or `-c`, and `bash` / `sh -c` is now checked with the same rules (up to two levels).
- When a startup entry, service or scheduled task keeps its name but what it runs changes, it is now listed under "Security" on the timeline. Only a fingerprint of the content is added to `security.json`, never the text; changes to version numbers inside file paths don't count; the first run after upgrading only records what each item runs now and lists no change for that (items added while Task Manager TM was closed are still listed as new, as in 1.5.0). To do this, the shortcuts and file contents in the Startup folders, each service's `ImagePath` and `ServiceDll`, and the actions of scheduled tasks are now read.
- The note beside "Ask me before AI changes anything" says what happens when it is off; a reminder appears when running as administrator with the AI connection on and "Ask me first" off.
- File Manager FM is found under both its old and new program names.

Reported by Edward.dw.Hsieh. Thank you.

## What's new in 1.5.0

- "Left by AI" list: uses the process data already being sampled (name, parent, creation time, command line, CPU time, I/O, memory, listening ports) to work out in memory which programs AI tools started and never closed. No additional system data is read and no extra background scanning runs. Only the entries the user marks "Keep" (PID and creation time) are written to the settings file. Ending programs uses the existing confirmation and end-task path.
- Docker container names: when the Connections page is open or an AI tool asks for ports, and a Docker program is listening, Task Manager connects to the local named pipe `\\.\pipe\docker_engine` and sends one `GET /containers/json` (read-only; only container names and published ports are used; not repeated within 10 seconds; abandoned after 2 seconds). The pipe is opened at "identification" level, so the server cannot act as the user. Nothing is stored, nothing goes over the network, docker.exe is not run.

## What's new in 1.4.1

Two more security notices: no Windows cumulative update installed for more than 45 days, and a WebView2 version in use that was installed more than 60 days ago. The only additions are reading two registry locations and one folder's creation time (see "What the security notices read"): standard user rights, read-only, no network, no Windows notification.

## What's new in 1.4.0

AI tool queries take an optional `fields`, so the reply keeps only the listed fields. `tm-ai.exe` simply drops the other fields from the reply on its side: what can be read, the permission switches, confirmations, the records read and the files stored are all unchanged.

## What's new in 1.3.0

### Working with File Manager FM

- Finding File Manager FM: first a running `FileManagerFm.exe` or `fm.exe` (FM is renamed from 1.8.1; both are accepted, the new name first) of the same user and logon session (processes are listed and its full path read), otherwise those two files in `%LOCALAPPDATA%\Programs\FileManagerFm\`. It counts only if the product name in its version information is 「檔案總管 FM」 and the version is 1.6.0 or later. Looked up in the background when a window opens or comes to the front, at most every 30 seconds. If not found, nothing related is shown.
- Starting FM: only when the user picks "Open folder in File Manager FM" from a right-click menu, the program found is run with `--select <full path>` (arguments passed separately). When Task Manager TM runs as administrator, FM is started through File Explorer so that it is not elevated.
- `tm.exe --select-process <PID> <creation time>` (used by File Manager FM): **it only selects that program on the Details page; nothing is ended or run**. If the creation time does not match (the PID was reused) or the program has ended, it only says it has exited. If Task Manager TM is already open, the new process hands the request to the most recently used window of the same user with a window message (`WM_COPYDATA`, fixed 12 bytes) and exits; a malformed message is dropped. An elevated window accepts this message from a normal process.
- Reading FM's AI log: `%LOCALAPPDATA%\FileManagerFm\ai-log.jsonl`, **read-only** (FM may write or delete it at the same time), never changed or cleared; unreadable lines are skipped. Its entries appear on the timeline, in summaries and in replies to AI tools; an incident snapshot takes in the entries that exist within 2 minutes either side.
- APIs used: `CreateToolhelp32Snapshot`, `OpenProcess` (query only), `OpenProcessToken`, version information queries (finding FM); `SetWindowSubclass`, `SetPropW`, `EnumWindows`, `SendMessageTimeoutW`, `ChangeWindowMessageFilterEx`, `AllowSetForegroundWindow` (handing the request to an open window).

### Additional records read by the timeline

See the 1.3.0 rows under the event timeline records below. `EvtSubscribe` is also used to be told of new events, only these (marked "serious events" in the table, plus program crashes and hangs): in the System log `Microsoft-Windows-Kernel-Power` 41, `Microsoft-Windows-WER-SystemErrorReporting` 1001, `stornvme` / `storahci` 129 and 11, `disk` 7, 11, 51, 153 and 154, and `Microsoft-Windows-WHEA-Logger` (Critical and Error levels); in the Application log `Application Error` 1000 and `Application Hang` 1002.

### Serious event alerts and incident snapshots

- Serious event alerts are on by default (can be turned off in Settings): blue screen or unexpected shutdown, disk error, hardware error (WHEA), the same program crashing 3 or more times in 10 minutes. Once per kind every 6 hours. Alerts only; no action is taken.
- Incident snapshots: one file is written when an alert appears, a program crashes or stops responding, or a blue screen, disk or hardware error happens. It holds the reason, the usage records that exist within 2 minutes before and after, with the names of the busiest programs each second, the 20 busiest programs at that moment (name and CPU, memory, disk and network use) and the events of that time (including AI actions, which may hold file paths). **No command lines.** One snapshot holds at most 20 busiest programs, 100 events and 10 reasons. Not encrypted; kept on this PC, and Task Manager TM itself does not upload it. If you turn on the AI connection, AI tools can read it and may send it to their service. Things that happened while Task Manager TM was closed are not saved afterwards, unless they had just happened (within 2 minutes).
- Location `%LOCALAPPDATA%\TaskManagerTm\incidents\`, at most 50 files, 30 days and 20 MB in total; can be cleared in Settings.

### AI tools

- New tools `overview` and `report`; `events` gains the `snapshot` parameter (read one incident snapshot) and `snapshots[]`; `job` gains `wait_seconds` (at most 50; while waiting for the user's confirmation it returns at once with `awaiting_confirmation`); the event list in `overview` comes with `events_range`; an incident snapshot too large for AI is trimmed, with the number left out in `events_omitted`; for a File Manager FM action whose record can't tell whether the user was asked, the value is `unknown`; every tool gains an optional `task` (1–40 letters, digits, `-`, `_`; only for grouping, written to the AI log, authorizes nothing).
- Two MCP prompts, `slow_computer` and `cannot_delete` (text of the steps only).
- `overview` returns the path, signature, publisher, user name and command line of the busiest programs; command lines follow the existing masking and the "Show AI command lines and window titles" switch. Permissions and confirmations are unchanged.

## How to get it

Download from `https://github.com/edward-tools/task-manager/releases`. There is an installer (`.msi`) and a portable version (file name ends in `-portable.zip`). For the portable version, extract the whole archive and run `tm.exe`. It writes no installation registry entries and creates no shortcuts. Settings and history are stored in the same places as for the installed version. The install and uninstall notes below apply to the installer.

The installer on the release page is named `task-manager-tm-1.5.1-x64.msi`.

## Install location and uninstall

- Per-user install only: `%LOCALAPPDATA%\Programs\TaskManagerTm\`. The MSI does not need administrator rights.
- Contents: `tm.exe`, `tm-admin.exe`, `tm-dump.exe`, `tm-ai.exe`, `agent\` (six text documents: four in Traditional Chinese or for installation, including install instructions in English, and the English skill file and agent guide in `agent\en\`), `docs\使用說明.html`, `docs\user-guide.html`, `docs\THIRD-PARTY-LICENSES.html` (each of the three is a single local web page that loads no external resources). Uninstalling removes them.
- The only other items created are one Start menu shortcut, one desktop shortcut, and `HKCU\Software\TaskManagerTm` for installation records (including `Language`, the language chosen at install time). The shortcut name follows the install language: "工作管理員 TM" for Traditional Chinese, "Task Manager TM" for English. In Installed apps the name is always "工作管理員 TM".
- The installer UI is available in Traditional Chinese and English. It uses no custom actions.
- No driver, no Windows service, no scheduled task, no autostart, no global keyboard or mouse hooks.

| Action | Command |
|---|---|
| Silent install | `msiexec /i task-manager-tm-1.5.1-x64.msi /qn` |
| Silent install with a set language | `msiexec /i task-manager-tm-1.5.1-x64.msi /qn TMLANG=en` (or `TMLANG=zh`; if omitted, it keeps the language chosen last time, or follows Windows on a first install) |
| Silent uninstall | `msiexec /x task-manager-tm-1.5.1-x64.msi /qn` |
| Extract only, to inspect the contents | `msiexec /a task-manager-tm-1.5.1-x64.msi TARGETDIR=C:\Temp /qn` |

The installer does not close running programs and does not reboot on its own. You can upgrade while Task Manager TM is open. The running copy keeps going, and the new version starts after you close and reopen it. A successful install may return 0 or 3010. Treat both as success. 3010 is common when upgrading while the program is open: a reboot only cleans up renamed old files, and the program works without it. Uninstalling does not delete the user's settings and history (see below).

Upgrading from 1.0.2 or earlier: fully exit Task Manager TM first (including the system tray icon), then install. If it is still running and the user has approved a UAC prompt (`tm-admin.exe` is holding `tm-dump.exe`), an interactive install shows error 1310 or a message asking you to check that you have permission. Click Cancel, exit Task Manager TM, and install again. A silent install returns 1603 and leaves the old version untouched.

After upgrading from 1.1.0, if a 1.1.0 window is still open, the new version shows alerts during that time but does not write them to the Past alerts list. Once all old windows are closed (including the tray icon), the new version takes over saving them. No restart of the new version is needed.

Another case that returns 1603: a memory dump is being created **with administrator rights**. Wait for it to finish and install again. A dump created with standard rights does not affect installation.

Some computers may have had a failed upgrade with an installer for 1.0.2 or earlier, where Task Manager TM no longer appears in Installed apps but its files are still there. On these, installing 1.5.0 directly works (do not reinstall the old version first; that returns 1603). When you later uninstall on such a computer, program files, shortcuts and registry values may be left behind (the old version's component registration is still there). Delete these items manually: `%LOCALAPPDATA%\Programs\TaskManagerTm\`; "工作管理員 TM.lnk" ("Task Manager TM.lnk" if English was chosen at install) on the desktop and in the Start menu (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\`); and `HKCU\Software\TaskManagerTm`. After you delete the files by hand, Windows may still hold the old installation registration. This does not affect reinstalling or use.

## The four executables

| File | What it does | When it runs | Privileges |
|---|---|---|---|
| `tm.exe` | Main program (UI, sampling, history, system tray, server side of the AI connection) | The user opens it | Standard user. It restarts itself elevated only when the user chooses "Run as administrator" |
| `tm-admin.exe` | Elevation helper. Performs actions and reads that need administrator rights for the main program | Started by `tm.exe` with `runas` (UAC prompt) when something needs elevation. It also runs `powercfg.exe /requests` for "What's keeping the PC awake" | Administrator |
| `tm-dump.exe` | Creates a memory dump file of a chosen process | When the user chooses "Create memory dump file" from the context menu | Same as the process that starts it |
| `tm-ai.exe` | Command-line and MCP interface for AI tools. Talks to `tm.exe` over a named pipe | When an AI tool calls it | Standard user |

### How long elevation lasts (please note)

Actions on screen and actions asked for by AI have separate elevation: when AI needs administrator rights it does not use the approval the user gave on screen, and Windows shows another UAC prompt for AI (and the other way round). The rules below apply to each side on its own.

After the user approves the UAC prompt once, `tm-admin.exe` stays running. **It exits on its own after 5 minutes with no requests** (time spent on work such as writing a dump does not count as idle). It also exits when `tm.exe` exits. The next time it is needed, a new UAC prompt appears. While it is running, actions from the same side (screen or AI) that need administrator rights **do not show another UAC prompt**. To withdraw the elevation, close Task Manager TM. From 1.1.5 you can also choose "Release now" on screen; the helper ends at once (after finishing a dump it is writing). While `tm.exe` itself is running as administrator, neither screen nor AI actions show a prompt. AI requests that involve system-critical processes or `realtime` priority still require the user to confirm in the Task Manager TM window.

`tm-admin.exe` enables `SeDebugPrivilege` at startup and while it runs. Reason: if elevation used a different administrator account, it could not open the signed-in user's processes without this privilege.

Self-imposed restrictions of `tm-admin.exe`: at startup it records the contents of `tm-dump.exe` in the same folder, runs it for a dump only if the contents still match, and other programs cannot modify it during the dump. The parent process must be the original process that started it, still alive, and located in the same folder. The pipe name uses a 128-bit random value, the pipe accepts a single local connection, and the helper verifies that the other end is its parent process. It exits when the parent process ends. Release builds also carry the SHA-256 of the `tm-dump.exe` of the same version: before creating a dump with administrator rights (`tm-admin.exe`, or an elevated `tm.exe`) it is checked, and on a mismatch it is not run and no file is created. Compare with `Get-FileHash` on the files in the install folder. In release builds `tm.exe` carries the SHA-256 of the `tm-admin.exe` of the same version and checks the contents and real location before starting it, holding the file so that other programs cannot change it meanwhile; on a mismatch it is not started (and no UAC prompt appears). All four executables load their imported DLLs, including the ones those bring in, from System32 only. In 1.2.1 and earlier the indirectly loaded ones were not covered: a fake DLL with the same name placed in the program folder could be loaded, which mainly affects the portable version kept in a shared or download folder. Updating is recommended, with the portable version in a folder of its own. When a dump is not completed, only the file created by this attempt is deleted; if the chosen location leads elsewhere (a folder link), no file is created.

## Network

- The import tables of `tm.exe`, `tm-admin.exe`, `tm-dump.exe` and `tm-ai.exe` contain no networking libraries such as `ws2_32`, `winhttp` or `wininet`. The program makes no outbound connections of its own, has no update check and sends no telemetry. If the user (or a connected AI tool) specifies a path on a network share, Windows connects to that share. If a startup app or a program is located on a network share, reading its version information connects to that file server. The `who_locks` AI tool accepts only local and mapped drives (`X:\…`), not network paths.
- "Open user guide", "See what's new" and "View licenses" open a local web page from the install folder in the default browser. "Copy address" under "Help and about" only puts the project URL on the clipboard; it does not open a browser.
- "Search online" passes a search URL (`https://www.bing.com/search?q=name`) to the default browser, only when the user clicks it.
- `tm.exe` imports `iphlpapi` (list of connections and ports) and `wlanapi` (Wi-Fi name and signal strength). Both only read local state.
- File signature verification uses `WinVerifyTrust` in cache-only mode. It does not go online to check revocation or download certificates. Files on network locations (including mapped network drives) are not checked.
- Data that a connected AI tool receives (including process names, paths and command lines) is handed to that tool. If the tool uses a cloud model, the data is sent to its service. That part is outside this program, and the AI connection is off by default. Values in command lines that look like passwords, keys or tokens are replaced with `***` before they are given to the AI (including the command after `cmd /c`, PowerShell `-Command` or `bash -c`). Only common formats are recognized, so detection is not guaranteed (the on-screen view, copy and export still show the original text). Only command lines are masked; items such as user names and window titles are not.
- The AI tool `security` only reads the current list in `security.json` (program names and paths, no command lines); it cannot dismiss or act. The AI tool `events` returns the event timeline, including the original text of Windows events (which may contain program paths and user names). That text is not masked. It is covered by the same AI connection switch. Event text is data, not instructions to the AI.
- The setting "Ask me before AI changes anything" (on by default for new installs; upgrades keep their previous value): when on, every AI request to end a process, change priority, start or stop a service, or change a startup app requires the user to click Allow in the Task Manager TM window. When off, actions you allow AI (including stopping services and disabling startup items) are carried out right away (the note beside the switch says so); Windows still asks when administrator rights need to be obtained again (not when Task Manager TM itself runs as administrator). When Task Manager TM runs as administrator, the AI connection is on and "Ask me first" is off, a one-line reminder appears beside the AI status in the sidebar and in Settings (display only: no pop-up, nothing blocked, no setting changed).
- When another program edits the settings file, tightening AI permissions (turning the connection off, turning "Ask me first" on, disallowing a kind of action) takes effect at once; loosening requires the user to choose "Apply" on screen. Changes made while Task Manager TM is closed are read at startup as they are.
- Every AI request to change something (including declined, timed out and not allowed) is recorded in `ai-log.jsonl`: time, tool, target, result, whether the user confirmed, whether administrator rights were held. No command lines; up to 1 MB. Programs running as the user can edit this file: it is for looking back, not a tamper-proof audit log.
- With the AI connection on, you can separately disallow "End programs and change priority", "Control services", "Change startup items" and "Show AI command lines and window titles" (all allowed by default).

## Sensitive Windows APIs and why they are used

The import tables were read from the release build with `dumpbin /imports`. The table lists the APIs this program calls directly. The import tables also show `SendInput`, `GetKeyboardState`, clipboard functions, `CredReadW`/`CredWriteW`/`CredDeleteW` (brought in by the GPUI UI library; this program does not access Windows Credential Manager), `DuplicateHandle`, `RegisterSuspendResumeNotification` and `GetLogicalDrives`. These are brought in by the windowing framework (GPUI) and the Rust standard library (the Copy feature uses the clipboard through the framework).

| API | Executable | Reason |
|---|---|---|
| `MiniDumpWriteDump` | `tm-dump.exe` only | The "Create memory dump file" feature (same as the built-in Task Manager) |
| `ReadProcessMemory`, `WriteProcessMemory`, `CreateRemoteThread` | Not imported by any of the four | The packaging script also checks that `tm.exe` and `tm-ai.exe` contain none of these names, nor `MiniDumpWriteDump` |
| `OpenProcess`, `TerminateProcess` | `tm.exe`, `tm-admin.exe` | Query process information, "End task". The other two executables also import them (brought in by the Rust standard library) |
| `SetPriorityClass`, `SetProcessAffinityMask`, `SetProcessInformation` | `tm.exe`, `tm-admin.exe` | Priority, affinity, Efficiency mode. For programs the user has marked "Always use Efficiency mode in background", `tm.exe` turns it on and off automatically (only while Task Manager TM is open; on a normal exit it tries to restore what it turned on. Processes it lacks rights to cannot be changed, and may not be restored) |
| `GetForegroundWindow`, `GetWindowThreadProcessId`, `EnumChildWindows`, `GetClassNameW` | `tm.exe` | "Always use Efficiency mode in background": while the list has programs on it, checks every 0.5 seconds which program is in the foreground. No hooks |
| `GetSystemPowerStatus` | `tm.exe` | Battery page, and the "Only on battery" condition |
| `SetupDiGetClassDevsW`, `SetupDiEnumDeviceInterfaces`, `SetupDiGetDeviceInterfaceDetailW`, `CreateFileW`, `DeviceIoControl` (`IOCTL_BATTERY_QUERY_*`) | `tm.exe` | Battery page: finds battery devices and queries charge, capacity, wattage and cycle count. The device is opened with read/write access (required by the query commands), and only query commands are sent. On computers without a battery no device is found and the page is not shown |
| Task Scheduler COM (`ITaskService`) | `tm.exe` | "How was this started": lists scheduled tasks and checks which one runs this file. Read-only; nothing is created or modified |
| `OpenProcessToken`, `LookupPrivilegeValueW`, `AdjustTokenPrivileges`, `SetTokenInformation` | `tm.exe`, `tm-admin.exe` (`OpenProcessToken` also in `tm-ai.exe`) | Check whether a process is running as administrator and who is at the other end of a pipe; enable `SeDebugPrivilege` (helper), the privilege to raise base priority (when setting realtime), and the UAC virtualization toggle |
| `OpenSCManagerW`, `OpenServiceW`, `StartServiceW`, `ControlService` | `tm.exe`, `tm-admin.exe` | Service list, start and stop. Does not create services or change their configuration |
| `RegCreateKeyExW`, `RegSetValueExW` | `tm.exe`, `tm-admin.exe` | Enable or disable startup apps (`Explorer\StartupApproved` and the startup state of Store apps) |
| `ShellExecuteExW` | `tm.exe`, `tm-admin.exe` | "Run new task", open file location, elevated launch |
| `WTSDisconnectSession`, `WTSLogoffSession`, `WTSSendMessageW`, `WTSConnectSessionW` | `tm.exe`, `tm-admin.exe` | Disconnect, Sign out, Send message and Connect on the Users page |
| `GetThreadWaitChain` | `tm.exe`, `tm-admin.exe` | "Analyze wait chain" |
| `RmStartSession`, `RmGetList` | `tm.exe` | "Who's using a file" |
| `NtQuerySystemInformation`, `NtQueryInformationProcess`, `DeviceIoControl` | `tm.exe` and others | Process list, performance figures, disk information |
| `SruQueryStatsEx`, `SruFreeRecordSet` (`srumapi.dll`, loaded at run time from System32 only) | `tm.exe` | CPU time in "App history": queries Windows for the current user's usage records. No elevation, read-only |
| `GetDiskFreeSpaceExW`, `GetDevicePowerState`, `DeviceIoControl` (storage device queries) | `tm.exe` | Free disk space and temperature; queried every 30 seconds only while someone is viewing. If the "Free disk space below" alert is on, free space (not temperature) is also checked every 30 seconds when nobody is viewing. It first checks whether the drive is awake and does not query sleeping drives; an HDD is asked for its temperature only if it was read or written in the last 30 seconds, so it is not woken up. Drive letters come from performance counter instance names. No administrator rights needed |
| `PdhOpenQueryW` and related performance counter functions, `CallNtPowerInformation` | `tm.exe` | Utilization, CPU power draw (Energy Meter counters), performance limit, per-core clock speed. No administrator rights, no driver |
| `PowerSettingRegisterNotification` | `tm.exe` | Detects when the display is off, and pauses sampling while it is |
| `QueryInterruptTimePrecise`, `QueryUnbiasedInterruptTimePrecise` | `tm.exe` | Tells whether a gap in the multi-day history is due to the computer sleeping |
| `EvtQuery`, `EvtNext`, `EvtRender` (`wevtapi.dll`) | `tm.exe` | Readable by a standard account; read-only. When viewing the 24-hour, 7-day and 30-day graphs, reads power-on, shutdown and sleep events from the System log (last 32 days) to mark "PC off". When the user checks "How was this started", reads crash (1000) and not-responding (1002) events from the Application log; when checking a service's history, reads Service Control Manager events from the System log (last 30 days). AI tools querying a single process or service also trigger these reads, and the results are given to the AI tool |
| `EvtQuery`, `EvtNext`, `EvtRender`, `EvtOpenPublisherMetadata`, `EvtFormatMessage` (`wevtapi.dll`): event timeline | `tm.exe` | See "Event logs read by the event timeline" below. Read-only; gets the original event text |
| `QueryDosDeviceW` (`Scsi0:` to `Scsi31:`) | `tm.exe` | The event timeline matches controller events to a disk model; only when there are disk events |
| `CreateNamedPipeW`, `CreateMutexW` | `tm.exe` | Pipes for the elevation helper and the AI connection; prevents multiple windows from recording the same data twice |
| `RegisterHotKey`, `Shell_NotifyIconW` | `tm.exe` | Custom hotkey to bring up the window (none set by default), tray icon and notifications |
| `GetExtendedTcpTable`, `GetExtendedUdpTable` | `tm.exe` | The Connections page and port queries by AI tools: lists local TCP/UDP connections and the owning processes. Read-only |
| `EnumWindows`, `InternalGetWindowText`, `ShowWindowAsync`, `SetForegroundWindow` | `tm.exe`, `tm-admin.exe` | Identify "Apps", read window titles, window actions such as "Switch to", and bring its own window to the front |
| `WinVerifyTrust`, `CertGetNameStringW`, `CryptCATAdminAcquireContext2`, `CryptCATAdminCalcHashFromFileHandle2`, `CryptCATAdminEnumCatalogFromHash`, `CryptCATCatalogInfoFromContext` | `tm.exe` | Verify digital signatures of programs (embedded signatures, and catalog signatures used for Windows system files) and get the publisher name; local cache only, no network access |
| `WTSEnumerateSessionsExW`, `WTSQuerySessionInformationW`, `WTSEnumerateProcessesExW` | `tm.exe`, `tm-admin.exe` (`WTSEnumerateSessionsExW` only in `tm.exe`, `WTSEnumerateProcessesExW` only in `tm-admin.exe`) | Sign-in sessions and account names on the Users page; the helper finds which account owns other users' processes |
| `CreateToolhelp32Snapshot`, `QueryFullProcessImageNameW`, `GetNamedPipeServerProcessId` | `tm-ai.exe`, `tm.exe`, `tm-admin.exe` (`GetNamedPipeServerProcessId` only in `tm-ai.exe` and `tm-admin.exe`) | AI connection and elevation helper: find whether Task Manager TM is running and confirm that the other end of a pipe is this program. `tm.exe` also uses them to find running programs on the "Background Efficiency mode" list |

## Event logs read by the event timeline

Read in the background while the 30-minute, 24-hour, 7-day or 30-day graph is shown on the Performance page (once a minute while open), and when an AI tool calls `events`, `overview` or `report`. While Task Manager TM is open it also reads at start-up and when a new serious event, program crash or hang appears (for alerts and snapshots), and once more when each snapshot is completed about 2 minutes later. Only the last 30 days. Standard user rights; the Security log is not read; event logs are never cleared or written; no network; events are not stored separately (except in incident snapshots; the security notices keep the names and times of the changes they see; see the next section).

| Log | Provider | Event ID |
|---|---|---|
| System | `Microsoft-Windows-Kernel-Power` (serious events) | 41 |
| System | `Microsoft-Windows-WER-SystemErrorReporting` (serious events) | 1001 |
| System | `stornvme`, `storahci` (serious events) | 129, 11 |
| System | `disk` (serious events) | 7, 11, 51, 153, 154 |
| System | `Display` | 4101 |
| System | `Microsoft-Windows-Resource-Exhaustion-Detector` | 2004 |
| System | `Service Control Manager` | 7031, 7034 |
| Application | `Application Error` (program crashes, also subscribed) | 1000 |
| Application | `Application Hang` (not responding, also subscribed) | 1002 |
| System | `Microsoft-Windows-WHEA-Logger` (1.3.0, serious events) | Critical and Error levels |
| System | `Microsoft-Windows-WindowsUpdateClient` (1.3.0) | 19, 20 |
| System | `Microsoft-Windows-Kernel-Boot` (1.3.0) | 27 |
| System | `Microsoft-Windows-Kernel-General` (1.3.0) | 13 |
| System | `Microsoft-Windows-Kernel-Power` (1.3.0) | 109 |
| Application | `MsiInstaller` (1.3.0) | 1033, 1034 |
| Microsoft-Windows-Partition/Diagnostic | (the whole log) | 1006 (only when there are disk events, to identify the disk model; includes model and serial number, and the serial number is only compared locally) |

It also reads the time of the oldest entry in each log, to say how far back the records go. The same timeline lists Task Manager's own `ai-log.jsonl`. It also lists File Manager FM's (see above). Installs and removals cover programs installed with an .msi (Windows Installer); others may not show up.

## What the security notices read

On by default (can be turned off in Settings; stored as `security_off` in `settings.json`). Only while Task Manager TM is running; standard user rights; read-only, no system setting is changed, nothing is blocked or ended; no network, no scanning of file contents, no driver.

| What is read | How often |
|---|---|
| The process list already being sampled (name, location, parent, signature, elevation, command line) | Judged about every 10 seconds |
| Programs listening on an external network interface (TCP listener table) | Every minute |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU` (Run dialog history) | Every minute |
| Event logs `Microsoft-Windows-Windows Defender/Operational` (1116 detection, 5007 exclusion changes) and `System` (104 log cleared), last 30 days | Every minute |
| When Windows cumulative updates were installed: subkeys of `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages` whose name starts with `Package_for_RollupFix` or contains `hotpatch` (`CurrentState`, `InstallTimeHigh`, `InstallTimeLow`) | Every hour |
| WebView2 version and location: `pv` and `location` under `HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}` (otherwise `HKCU\Software\Microsoft\EdgeUpdate\Clients\…`), and the creation time of that version's folder | Every hour |
| Virus protection and firewall state from Windows Security Center (`wscapi.dll`, loaded from System32 only), SmartScreen, vulnerable driver blocklist, memory integrity (registry) | Every hour |
| Startup entries (`Run`, `RunOnce`, Startup folders), services (registry), scheduled tasks (Task Scheduler COM; under `\Microsoft\` only those whose action points to a user-writable location) | Every hour |

Written: `security.json` (see "Where data is stored"): names of startup entries, services and tasks already seen and a fingerprint of what each one runs, paths of known listening programs and names of known remote control software, the dismissed list, the current items (with program paths, which may contain user names) and the changes on the timeline. **No command lines or command contents are stored**: for Run history and hidden PowerShell only the program name and a fingerprint of the command. The same folder also has `security.lock`, used while writing; an unreadable `security.json` is renamed to `security.broken-*.json` and kept. Windows notifications are sent only for: a system program name used wrongly, Run history, protection off, and Defender detections.

## Child processes and pipes

- Child processes: `tm-admin.exe` and `tm-dump.exe`. In addition, system tools opened only by user action (Resource Monitor, the Services console, file locations, the browser, Settings pages, the debugger registered in the Windows registry). When the user clicks "What's keeping the PC awake", `tm-admin.exe` (or `tm.exe` if running as administrator) runs `powercfg.exe /requests` from the system directory. Read-only.
- Named pipes (all reject remote connections): `\\.\pipe\tm-admin-<PID>-<random>` (elevation helper) and `\\.\pipe\TaskManagerTm.AI.<user SID>` (AI connection; exists only while it is on). It also connects as a client to Docker's `\\.\pipe\docker_engine` (only in the case described under 1.5.0).

## Where data is stored

| Location | Contents |
|---|---|
| `%LOCALAPPDATA%\TaskManagerTm\settings.json` | Settings (renamed to `settings.broken-*.json` if corrupted). Includes full paths of the programs the user has pinned, ignored, or set to always use Efficiency mode in background (paths may contain the user name) |
| `%LOCALAPPDATA%\TaskManagerTm\settings-new.json` | A second copy of the settings added since 1.1.1 (display language, tray icon bar, pinned list, ignored list, extra content shown in Mini view, the individual AI switches and "Ask me before AI changes anything", the Background Efficiency mode list and "Only on battery", and the security notices switch), so they can be recovered after an older version's window rewrites `settings.json` |
| `%LOCALAPPDATA%\TaskManagerTm\history\` | Multi-day history: per-minute system totals and the names of the few programs using the most CPU, memory, disk, network and GPU at that time. Kept 30 days, 64 MB maximum |
| `%LOCALAPPDATA%\TaskManagerTm\history\alerts.jsonl` | Past alerts: time and alert text (including program name, PID, usage). Kept 30 days, 2000 entries maximum, not encrypted; Task Manager TM itself does not upload them. When the AI connection is on, AI tools that query the history receive these too and may send them to their service |
| `%LOCALAPPDATA%\TaskManagerTm\ai-log.jsonl` | AI action log (includes program names, PIDs, service and startup item names). Up to 1 MB, oldest entries dropped; can be opened and cleared in Settings |
| `%LOCALAPPDATA%\TaskManagerTm\incidents\` | Incident snapshots (content and limits above) |
| `%LOCALAPPDATA%\TaskManagerTm\serious.json` | How far serious events have been checked and when each kind was last alerted |
| `%LOCALAPPDATA%\TaskManagerTm\cpu-history.json`, `history-since.txt` | App history |
| `%LOCALAPPDATA%\TaskManagerTm\security.json` | What the security notices remember (see "What the security notices read"); up to 500 timeline changes, 30 days |
| `%TEMP%\tm-whats-new.html` | A small web page written when you click "See what's new"; it only jumps to that section of the user guide |
| Memory only | Per-process graphs (last 30 minutes), gone when the program is closed |
| Locations chosen by the user | Exported CSV (default: Documents) and dump files (contain the process's full memory, which may include passwords and other secrets) |

To clean up completely after uninstalling, delete `%LOCALAPPDATA%\TaskManagerTm\`.

## Not digitally signed

**Neither the installer nor the executables are digitally signed.** Windows may show "Unknown publisher" or a SmartScreen warning. Verify the files with the hashes below.

Starting with 1.1.3, the installer and portable version on the release page are built from the public source code on GitHub's machines and come with a build provenance attestation, which you can check with `gh attestation verify`. The method is described in the project README. It proves where the file came from; it is not a code signature.

## Verifying hashes

The hashes are in `SHA256SUMS.txt` on the release page. In PowerShell, in the download folder, run `Get-FileHash <file> -Algorithm SHA256` and compare the result with the line for the same file name. The installer is `task-manager-tm-1.5.1-x64.msi` and the portable version is `task-manager-tm-1.5.1-x64-portable.zip`.

## If antivirus or EDR blocks it

This program's behavior (enumerating processes, ending processes, reading and writing startup entries, an elevation helper, memory dumps) is likely to be flagged by behavioral detection. Before release it was scanned with Microsoft Defender, which is built into Windows, and no problems were reported. Other antivirus or EDR products may give different results; please check your management console for detections. If you need to allow it: use the hashes in `SHA256SUMS.txt` on the release page for the downloaded installer and portable version; for the installed program files, get each hash with `Get-FileHash`, or use the install path.
