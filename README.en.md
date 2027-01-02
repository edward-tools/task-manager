# Task Manager TM

[![ci](https://github.com/edward-tools/task-manager/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/edward-tools/task-manager/actions/workflows/ci.yml)

[繁體中文](README.md) · **English**

A task manager for Windows written in Rust (the interface uses [GPUI](https://github.com/zed-industries/zed)). The interface is available in English and Traditional Chinese: pick one during setup and change it any time in Settings. The portable version asks on first start.

![The Processes page](docs/images/processes-en.png)

![Demo: sort processes, then click a moment on the 24-hour graph to see who was busiest](docs/images/demo-en.gif)

## What it adds to the built-in one

- **Connections and ports**: which program has which port open, and where it connects; ports opened by Docker show the container name.
- **30 days of history**: the built-in graphs show only the last 60 seconds. Here you can look back 30 days, click a moment to see who used the most CPU, memory, disk, network or GPU then, and export it. Sleep is shaded, and pointing at a gap says whether the PC was off or the program wasn't running.
- **Event timeline**: the history graphs mark crash, disk, graphics, memory, hardware, program, service, Windows update, install and removal, startup and shutdown events and AI actions (File Manager FM's too); click one to see who was busiest then (from the Windows event logs, the AI action log and security notices, no administrator rights; happening at the same time does not mean one caused the other).
- **Works with File Manager FM** (1.6.0 or later): "Open folder in File Manager FM" on right-click; when FM says a file is in use it can bring you here with that program selected.
- **Serious event alerts** (on by default, can be turned off): blue screen or unexpected shutdown, disk error, hardware error, a program that keeps crashing.
- **What just happened** and **incident snapshots**: a period on one page; the usage and busiest programs around the moment something went wrong.
- **Security notices**: mentions things that look out of the ordinary (a system program name in the wrong place, protection turned off, something Defender found, Windows not updated in a long time), with what was seen and why it is worth a look. Notices only, nothing is blocked; it is not antivirus and does not scan files; you can turn it off.
- **Disk free space and temperature**, **CPU watts, throttling and per-core speed**: no driver is installed; what can't be read shows "—".
- **Who's using a file**, when you can't delete it.
- **Background programs left by AI**: programs started by AI tools (Claude, Codex, Gemini CLI, Cursor) whose parent tool has ended or that have been idle for a long time, in one list; pick which to end.
- **What's keeping the PC awake**, with the reason.
- **Why the PC is slow**: when memory, CPU or disk is tight, the top of the window says so and names the biggest user.
- **One program's graph**, which you can pin to the top of the list.
- **Digital signature check**, without going online.
- **How was this started**: parent program, service, possibly matching startup items and scheduled tasks, and recent crashes.
- **Always use Efficiency mode in background** for programs you choose; it tries to restore them when you switch back (programs Windows won't let you change are not affected and may not be restorable).
- **Battery** details, on PCs that have one.
- **Alerts and a mini view**, with past alerts for 30 days.
- **CSV export**, copying of names, paths and command lines, and holding Ctrl to keep the list still.
- **A local interface for AI tools** (command line and MCP), off until you turn it on.

![The Performance page](docs/images/performance-cpu-en.png)

The program doesn't connect to the internet by itself: no update check, no telemetry. If you connect an AI tool, what it looks up is given to that tool.

## What AI tools can do

`tm-ai.exe` lets AI tools such as Claude Code, Codex and Antigravity look at this PC through the Task Manager TM you are running, and do what you ask. It is off until you turn on the AI connection, and the program has to be open.

For example: "My PC is slow, what's eating the CPU?", "What was the PC doing at 3 p.m. yesterday?", "What happened to my PC last night?", "What is using port 8080?", "Restart the print service."

With the connection on, you decide what AI may do:

| Switch | Covers | When off |
|---|---|---|
| See how the computer is doing | processes, performance, history, events, incident snapshots, security notices, ports, services, startup items | can't be turned off by itself |
| End programs and change priority | `end_process`, `set_priority` | look only |
| Control services | `service_control` | look only |
| Change startup items | `startup_set` | look only |
| Show AI command lines and window titles | those two fields | AI is told they aren't shared |

Everything is allowed by default.

AI can also get the whole current state in one call (`overview`), list background programs that AI tools left running (`ai_left` in `processes`), summarize a period (`report`), read incident snapshots and wait until an action is done before replying. Queries take an optional `fields` to get back only what is needed (not `report` or `job`). Tools that support MCP prompts offer two ready-made requests, "The PC is slow" and "I can't delete this" (in Claude Code: `/mcp__tm__slow_computer`, `/mcp__tm__cannot_delete`).

- **"Ask me before AI changes anything" is on for new installations**: you confirm each change in the program. Upgrades keep your previous setting.
- With it off, ordinary actions are done as soon as the AI asks. "Only when the user asks" is a rule written in the instructions for the AI.
- **Administrator actions** show the Windows prompt, unless the program already runs as administrator or a helper approved for AI is still running. An approval you gave for your own actions on screen doesn't count; Windows asks separately for AI. The helper closes after 5 minutes with nothing to do, and turning the AI connection off ends the one used by AI.
- **Ending a system-critical process, changing its priority, or setting realtime priority** always needs your confirmation.

It can't read other programs' memory, create dump files, start programs for you or change other Windows settings.

Looked-up data goes to the AI tool you connect, and with a cloud model possibly to its service. It includes program names, paths, command lines, window titles, your Windows user name, connection addresses and the text of Windows events (event text is not masked). Values in command lines that look like passwords or keys are replaced with `***`, but not all of them may be recognized. Tool descriptions and messages returned to AI tools follow the display language.

Setup for Claude Code, Codex and Antigravity: [agent/install-for-ai-tools.md](agent/install-for-ai-tools.md). For example, in PowerShell:

```powershell
claude mcp add --scope user tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

The skill file and the full agent guide are in English in [agent/en/SKILL.md](agent/en/SKILL.md) and [agent/en/AGENT-GUIDE.md](agent/en/AGENT-GUIDE.md); the Traditional Chinese versions are directly in `agent/`.

## Install

1. Download the `.msi` from [Releases](https://github.com/edward-tools/task-manager/releases).
2. Verify it as described under [How to verify a download](#how-to-verify-a-download).
3. Double-click it and pick a language. Windows 10 or 11 (x64); installed for the current user only, no administrator rights needed.

To skip installing, download `-portable.zip`, extract the whole folder and run `tm.exe`.

The installer has **no code signature**, so Windows may say it protected your PC.

The [user guide](docs/user-guide.html) opens in a browser; after installing, press F1 in the program. This program lists and ends processes, so security software at work may ask about it; the note for IT is at [docs/IT-notes-en.md](docs/IT-notes-en.md).

## How to verify a download

Starting with 1.1.3, the `.msi` and `-portable.zip` on the Releases page are built from the source in this repository on GitHub's own machines, and come with a build provenance attestation. Install the [GitHub CLI](https://cli.github.com/), sign in with `gh auth login`, then run this in PowerShell from your download folder (replace `1.3.0` with the version you downloaded):

```powershell
gh attestation verify .\task-manager-tm-1.3.0-x64.msi --repo edward-tools/task-manager --signer-workflow edward-tools/task-manager/.github/workflows/release.yml --source-ref refs/tags/v1.3.0 --deny-self-hosted-runners
```

A successful check means this project's release workflow built that exact file from the source at tag `v1.3.0`, and it has not been changed since. If the check fails, do not install it.

It proves where the file came from. It does not prove the program is free of problems, and it is not a Windows code signature, so Windows may still warn you when you run the installer.

Without the GitHub CLI you can compare the SHA-256 with `SHA256SUMS.txt` on the same page (this only shows that the download is not damaged, not where the file came from):

```powershell
Get-FileHash .\task-manager-tm-1.3.0-x64.msi
```

## Build it yourself

You need Windows x64, Rust (`x86_64-pc-windows-msvc`) and the C++ tools of Visual Studio Build Tools.

```
cargo build --release --locked
target\release\tm.exe --demo
```

`--demo` uses sample data and pretend actions. See `tm.exe /?` for other options. Tests: `cargo test --workspace`. Packaging: `powershell -File tools\build-release.ps1`.

## Changelog

[CHANGELOG.en.md](CHANGELOG.en.md)

## License

[MIT](LICENSE). The open source packages used and their licenses are in [docs/THIRD-PARTY-LICENSES.html](docs/THIRD-PARTY-LICENSES.html).
