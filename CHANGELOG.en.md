# Changelog

[繁體中文](CHANGELOG.md)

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
