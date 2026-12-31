# Changelog

[繁體中文](CHANGELOG.md)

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
