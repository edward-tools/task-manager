# Changelog

[繁體中文](CHANGELOG.md)

## 1.5.1 (2027-01-03)

Everything in this version comes from outside reports. **Reported by Edward.dw.Hsieh**. Thank you.

- **Passwords inside quoted commands are now hidden from AI too**: in the command after `cmd /c`, PowerShell `-Command` or `bash -c`, passwords become `***`. When it isn't clear what is a password, more is hidden rather than less, so a nearby word is sometimes hidden too. Task Manager's own window still shows the original.
- **Startup items, services and scheduled tasks that keep their name but run something different are now listed**: they appear under "Security" on the timeline, without a notification. Version updates don't count.
- The text beside "Ask me first" says what AI does directly when it is off. When Task Manager runs as administrator and won't ask first, a reminder appears by the AI status. It only informs; nothing is blocked.
- File Manager FM 1.8.1 renames its main program to `FileManagerFm.exe`; both the new and the old name are recognised.

**When upgrading**

- Your settings stay the same. The first run after upgrading only records what startup items run now; later changes are listed.
- If you use File Manager FM, update it to 1.8.1 as well.

## 1.5.0 (2027-01-02)

**New**

- **Find background programs left by AI tools**: on Processes, choose View → "Left by AI". It lists programs started by Claude, Codex/ChatGPT, Antigravity/Gemini CLI or Cursor whose parent tool has ended, or that have been almost idle for more than 6 hours, with who started them, how long they have run, how much memory they use and why they are listed. Select several and end them together (you first see exactly what will be ended), or choose Keep so they are not listed again.
- **Connections shows Docker container names**: for ports opened by Docker, the container name follows the owner, and you can search by it.
- AI tools can read both: `ai_left` in `processes` and `container` in `ports`.

**When upgrading**

- The usual screens and your settings are unchanged. The list never ends a program by itself and shows no notification.
- Programs that accept connections, or that run in an AI tool's terminal tab, are not selected to begin with, because you may want to keep them. "Probably" means the program was recognised from its command line only; TM did not see who started it.
- Container names are read only from Docker on this PC (read-only, no network), and only while Connections is open or an AI tool asks about ports.

## 1.4.1 (2027-01-02)

**New**

- **Security notices now include "not updated in a long time"**: when no Windows cumulative update has been installed for more than 45 days, or the WebView2 version in use (the Windows component many programs use to show web content) was installed more than 60 days ago, the "worth a look" list gets one more line with the date, how many days ago, and how to update. It goes away by itself after an update; once you choose "I know about this" it stays hidden, unless a later update gets old as well.

**When upgrading**

- It only reads records on this PC: no network access, no Windows notification, and it never updates anything for you. If nothing is out of date you will not see any change.

## 1.4.0 (2027-01-01)

**Improved**

- **AI tools can ask for just the fields they need**: queries take an optional `fields`. One measured example (sample data, listing 30 programs with only name and memory): the reply goes from about 9.3 KB to about 1.7 KB. The query tools accept it (not `report` or `job`); totals and ranges of a list are still included; a wrong name lists the valid ones.

**When upgrading**

- The screens and settings are unchanged. Without `fields` replies are as before. AI tools see the new parameter after they reconnect.

## 1.3.0 (2027-01-01)

**New**

- **Jump between File Manager FM and TM** (needs File Manager FM 1.6.0 or later): right-click a program or startup item for "Open folder in File Manager FM"; when FM says a file is in use it can bring you to TM with that program selected (selected only, never ended). A portable version is found only while running.
- **The timeline** adds Windows updates, installs and removals, startup and shutdown, hardware errors and FM's AI actions; you can show one kind only, AI actions of one request are folded together, and you can drag across a graph to select a period. Installs and removals cover programs installed with an .msi (Windows Installer); others may not show up.
- **Serious event alerts** (on by default, can be turned off): blue screen or unexpected shutdown, disk error, hardware error, the same program crashing 3 or more times in 10 minutes; once per kind every 6 hours.
- **What just happened**: usage peaks, events, AI actions and alerts of a period on one page, in time order; save as text or copy. It says what happened, not why.
- **Incident snapshots**: on an alert, a crash or a serious event, the usage records that exist within 2 minutes before and after and the busiest programs are saved (things that happened while TM was closed are not saved afterwards, unless within the last 2 minutes); at most 50, 30 days, 20 MB; can be cleared. No command lines.
- **AI tools**: `overview` (everything at once), `report`, reading snapshots, replying when an action is done, a shared id for one request, and two ready-made requests, "The PC is slow" and "I can't delete this".

**When upgrading**

- Your settings are unchanged. Serious event alerts and incident snapshots are new and on from the start.
- Snapshots are kept in `%LOCALAPPDATA%\TaskManagerTm\incidents\`; they hold program names and usage, and AI action entries may hold file paths.

## 1.2.2 (2027-01-01)

**Security fixes**

- In 1.2.1 and earlier, a fake DLL with the same name as a Windows component, placed next to the program, could be loaded by TM. This mostly concerns the portable version kept in a folder such as Downloads, where all sorts of files end up. These components are now loaded only from Windows' own folders.
- Updating is recommended. Keep the portable version in a folder of its own, not mixed with other downloads.

**Upgrade notes**

- No changes to features, screens or settings.

## 1.2.1 (2026-12-31)

**New**

- **Security notices**: when something looks out of the ordinary, a line at the top of the window says there are things to look at, with what was seen, why it is worth a look and what you can do. Notices only: nothing is blocked or ended. On by default; you can turn it off in Settings. It is not antivirus and does not scan files.
- **"Security" on the timeline**: new startup entries, services and scheduled tasks, changed Defender scan exclusions and the like are recorded on the event timeline.
- **AI tool `security`**: AI can read the same list. Read-only.
- **A sleeping graphics card shows the last temperature read**, marked "asleep".

**Security fixes**

- When AI needs administrator rights it no longer uses the approval you gave on screen; Windows asks separately (not when Task Manager TM itself runs as administrator).
- Before creating a dump as administrator, `tm-dump.exe` is checked against the one shipped with this version and is not run if it differs.
- System tool locations are asked from Windows instead of environment variables; names containing line breaks can no longer add a line to confirmation dialogs.

**Upgrading**

- Your settings stay as they are. Security notices are on by default; on the first run the startup entries, services and scheduled tasks you already have are treated as known.
- If you copied the skill file, copy the new `agent\en\SKILL.md` (Chinese: `agent\SKILL.md`) over it.

## 1.2.0 (2026-12-31)

**New**

- **Event timeline**: the 30-minute, 24-hour, 7-day and 30-day graphs on the Performance page now mark crash, disk, graphics, memory, program and service events and AI actions. The "What happened in this period" list below lets you click a line to jump to that moment and see the busiest programs. It only reads the Windows event logs, needs no administrator rights and does not read the Security log. Happening at the same time does not mean one caused the other.
- **AI tool `events`**: AI can read the same timeline, so you can ask "what happened to my PC last night?"

**Fixed**

- Program crashes in "How was this started", and "Recent stops and crashes" on the Services page, were empty on some versions of Windows. They now appear.

**Upgrading**

- Settings stay as they are. If the AI connection is on, AI tools get `events` after they reconnect, and it lets them see the text of Windows events.
- If you copied the skill file, copy the new `agent\en\SKILL.md` (Chinese: `agent\SKILL.md`) over it.

## 1.1.5 (2026-12-31)

The fixes in this version come from an external security review. **Reported by Edward.dw.Hsieh**. Thank you.

**New**

- **AI action log**: every time an AI tool asks to end a program, change priority, control a service or change a startup item, it is recorded, including requests that were not carried out. Open or clear the log in the AI section of Settings. Command lines are not recorded.
- **Give up administrator rights at any time**: after you approve the Windows administrator prompt, the window shows that administrator rights are held. Select "Release now" to end them.

**Fixed**

- While Task Manager TM is running, if another program edits the settings file to loosen AI permissions, the change takes effect only after you agree on screen. Stricter settings still apply right away.
- Before asking Windows for administrator rights, Task Manager TM checks that its helper program (`tm-admin.exe`) is the file shipped with this version. If it isn't, the helper is not started.
- System components that `tm.exe` needs at startup are loaded only from the Windows system folder.
- When an AI tool asks which program is using a file, only drives on this computer and mapped network drives are accepted, not network paths such as `\\server\...`. Your own lookups in the window are not affected.
- If creating a dump file fails or is cancelled, only the file created for that dump is removed.

**Upgrading**

- Your AI permission settings stay as they are.

## 1.1.4 (2026-12-30)

**New**

- **Replies to AI tools follow the language**: with the English interface, tool descriptions, replies, error messages and `tm-ai` help are in English. After you switch, the next call uses the new language; the tool list updates when the AI tool reconnects. Tool names, field names and codes are unchanged. Add `--lang zh` or `--lang en` to set the language of a single call.
- **English skill file and agent guide**: in `agent\en\` in the program folder.

**Fixed**

- If the old Task Manager TM window is still open after an upgrade, AI tools that reconnect are now told that it has been updated and to close it and open it again. Before, they could be told that the other end of the pipe wasn't the current user's Task Manager TM.

**Upgrading**

- With the Chinese interface everything reads as before, and your AI tool settings don't change.
- If you use the English interface and copied the skill file before, copy `agent\en\SKILL.md` over it.

## 1.1.3 (2026-12-30)

**New**

- **English interface**: pick a language during setup and change it later in Settings; it takes effect right away. The portable version asks on first start. There is also an English user guide and English setup notes for AI tools. Messages returned to AI tools are still in Chinese.
- **Separate switches for what AI tools may do**: end programs and change priority, control services, change startup items, and see command lines and window titles. All are allowed by default, including after an upgrade.
- **Project address**: copy it from Settings, under Help and about.

**Changed**

- **"Ask me before AI changes anything" is on for new installations**; upgrades keep your previous setting.
- The administrator helper `tm-admin.exe` closes after 5 minutes with nothing to do, and you are asked again the next time it is needed.
- After a long run with a lot of history, the program uses about 8 MB less memory than 1.1.2.
- The installer and portable zip on the Releases page are built from source on GitHub and come with a build provenance attestation (see "How to verify a download" in the README).

**Upgrading**

- Setup asks for a language once.

Earlier versions are described in the [Chinese changelog](CHANGELOG.md).
