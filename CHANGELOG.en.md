# Changelog

[繁體中文](CHANGELOG.md)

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
