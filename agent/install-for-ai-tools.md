# Connect Task Manager TM to AI tools

Once connected, an AI tool can see which programs on this PC are busiest, the state of CPU, memory, disk, network and GPU, the past 30 days of history, which program holds a port or file, and the services and startup items. When you ask, it can also end programs, change priority, start or stop services and disable startup items. For system-critical processes and `realtime` priority you have to confirm inside Task Manager TM. When administrator permission is needed, you answer the Windows prompt yourself.

When AI needs administrator rights, Windows **asks you separately**; an approval you gave on screen in Task Manager TM is not used. After you approve, it doesn't ask again while that helper is running (it closes after 5 minutes with nothing to do). Only when Task Manager TM (`tm.exe`) itself runs as administrator do actions requested by AI show no Windows prompt. System-critical processes and `realtime` still need your approval inside Task Manager TM.

To confirm every change yourself, turn on "Ask me before AI changes anything" in Settings. Ending programs, changing priority, controlling services and changing startup items then each need your approval. It is on for new installations; upgrades keep your previous setting. With it off, the ordinary actions you allow are done as soon as the AI asks, without asking you again.

With the AI connection on, you can turn off "End programs and change priority", "Control services", "Change startup items" and "Show AI command lines and window titles" separately. All are allowed by default. Looking at the computer is always available while the connection is on.

After you approve a Windows administrator prompt, the helper `tm-admin.exe` stays running and **closes after 5 minutes with nothing to do** (or when Task Manager TM closes). While it runs, administrator actions from the same side **don't show the Windows prompt again** (actions on screen and actions from AI are approved separately); afterwards you are asked again. To give up the permission at once, select "Release now" in the window; if Task Manager TM itself was started as administrator, close it instead.

Note: program names, paths, command lines and window titles are sent to the AI tool. What it looks up is given to the AI tool you connect; if the tool uses a cloud model, it is sent to that service. Values in command lines that look like passwords or keys are replaced with `***`, but not all of them may be recognized.

What `tm-ai` returns to the AI tool (tool descriptions, messages and errors) follows the language of Task Manager TM: English or Traditional Chinese. Tool names, field names and codes are the same in both. After you switch languages, the next call already replies in the new language; the tool list changes when the AI tool reconnects. An English skill file and agent guide are in `agent\en\`; the skill file and guide directly in `agent\` are in Traditional Chinese.

## Turn it on first

Open Task Manager TM, go to Settings and turn on "Let AI tools use Task Manager TM". While it is off, no AI tool can connect. Keep the program open while you use AI tools (minimized or in the tray is fine).

## Two ways to connect

- **MCP**: recommended. The AI sees all the tools directly.
- **Skill file** (`agent\en\SKILL.md`): tells the AI when to use the program, and to use the command line when MCP isn't connected. You can install it along with MCP.

You change the configuration files yourself; Task Manager TM and `tm-ai` never change them. The program is installed in `%LOCALAPPDATA%\Programs\TaskManagerTm\`, with these notes in its `agent\` folder. Run the commands in PowerShell.

For the portable version, replace `$env:LOCALAPPDATA\Programs\TaskManagerTm` below with the folder you extracted to.

If you edit a configuration file by hand, you need the full path:

```powershell
(Get-Item "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe").FullName
```

## Claude Code

Connect:

```powershell
claude mcp add --scope user tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

Remove: `claude mcp remove tm --scope user`

Skill file:

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\.claude\skills\task-manager-tm"
Copy-Item "$env:LOCALAPPDATA\Programs\TaskManagerTm\agent\en\SKILL.md" "$env:USERPROFILE\.claude\skills\task-manager-tm\"
```

## Codex

Connect:

```powershell
codex mcp add tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

Remove: `codex mcp remove tm`

Skill file:

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\.agents\skills\task-manager-tm"
Copy-Item "$env:LOCALAPPDATA\Programs\TaskManagerTm\agent\en\SKILL.md" "$env:USERPROFILE\.agents\skills\task-manager-tm\"
```

Since Codex CLI 0.176.0 the skill list gives only names by default. To let it pick the skill by its description, add the following to `%USERPROFILE%\.codex\config.toml` (if `[features]` already exists, add only the second line). Or just say "use the task-manager-tm skill".

```toml
[features]
omit_skill_descriptions = false
```

The Codex sandbox may stop the command line from reaching Task Manager TM (it replies `not_running`). Use MCP instead.

## Antigravity (agy)

Connect:

```powershell
agy mcp add tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

Remove: `agy mcp remove tm`

The skill file uses the same folder as in the Codex section. If you already copied it there, don't copy it again; if you don't use Codex, copy it once with the commands in that section.

For non-interactive runs such as `agy -p`, add `mcp(tm/*)` to `permissions.allow` in `%USERPROFILE%\.gemini\antigravity-cli\settings.json`. This lets Antigravity ask to end programs or stop services without asking you first, so add it only if you need it. Task Manager TM's own confirmations still apply: system-critical processes, `realtime`, and everything covered by "Ask me before AI changes anything".

## Other tools that support MCP

Add a standard input/output (stdio) MCP server: name `tm`, command the full path of `tm-ai.exe`, argument `mcp`. For a tool that can run commands but not MCP, give it the text printed by `tm-ai.exe guide --lang en` (the same as `agent\en\AGENT-GUIDE.md`).

## What it can do

<!-- tools -->
| Tool | Command line |
|---|---|
| `processes` | `tm-ai processes [--sort <sort>] [--filter <filter>] [--ai-left <ai_left>] [--limit <limit>] [--offset <offset>] [--fields <fields>] [--task <task>]` |
| `process` | `tm-ai process --pid <pid> [--created-filetime <created_filetime>] [--fields <fields>] [--task <task>]` |
| `performance` | `tm-ai performance [--fields <fields>] [--task <task>]` |
| `history` | `tm-ai history [--minutes <minutes>] [--from-unix-ms <from_unix_ms>] [--to-unix-ms <to_unix_ms>] [--at-unix-ms <at_unix_ms>] [--limit <limit>] [--fields <fields>] [--task <task>]` |
| `events` | `tm-ai events [--snapshot <snapshot>] [--minutes <minutes>] [--from-unix-ms <from_unix_ms>] [--to-unix-ms <to_unix_ms>] [--category <category>] [--limit <limit>] [--offset <offset>] [--fields <fields>] [--task <task>]` |
| `security` | `tm-ai security [--fields <fields>] [--task <task>]` |
| `ports` | `tm-ai ports [--port <port>] [--pid <pid>] [--listening <listening>] [--limit <limit>] [--offset <offset>] [--fields <fields>] [--task <task>]` |
| `who_locks` | `tm-ai who-locks --path <path> [--fields <fields>] [--task <task>]` |
| `services` | `tm-ai services [--filter <filter>] [--state <state>] [--limit <limit>] [--offset <offset>] [--fields <fields>] [--task <task>]` |
| `startup` | `tm-ai startup [--filter <filter>] [--limit <limit>] [--offset <offset>] [--fields <fields>] [--task <task>]` |
| `end_process` | `tm-ai end-process --pid <pid> --created-filetime <created_filetime> [--task <task>]` |
| `set_priority` | `tm-ai set-priority --pid <pid> --created-filetime <created_filetime> --priority <priority> [--task <task>]` |
| `service_control` | `tm-ai service-control --name <name> --op <op> [--task <task>]` |
| `startup_set` | `tm-ai startup-set --source <source> --name <name> --enabled <enabled> [--task <task>]` |
| `job` | `tm-ai job --id <id> [--wait-seconds <wait_seconds>] [--task <task>]` |
| `overview` | `tm-ai overview [--fields <fields>] [--task <task>]` |
| `report` | `tm-ai report [--minutes <minutes>] [--from-unix-ms <from_unix_ms>] [--to-unix-ms <to_unix_ms>] [--task <task>]` |
<!-- /tools -->

## Error codes

<!-- errors -->
| Code | Meaning and next step |
|---|---|
| `not_running` | Task Manager TM isn't open. Ask the user to open it. |
| `ai_off` | The AI connection is off. Ask the user to turn it on in Task Manager TM. |
| `busy` | Busy or timed out. Wait a few seconds and try again. |
| `bad_request` | A parameter is missing or wrong. Fix it as the message says. |
| `not_found` | The service, startup item, file or job wasn't found. Query again first. |
| `gone` | That process has already ended. Nothing more to do. |
| `replaced` | The PID now belongs to another program; nothing was changed. Query with `processes` again. |
| `needs_admin` | Administrator permission was needed and not given. Leave it to the user. |
| `user_declined` | The user said no or didn't answer; nothing changed. Don't retry; ask the user first. |
| `denied` | Windows didn't allow it (protected process or blocked by the system). |
| `unsupported` | This item or this PC doesn't support it. |
| `failed` | Another failure; see the message. |
<!-- /errors -->

If the user hasn't allowed a kind of action, the reply is not an error: the job `status` is `not_allowed` and the message says where to turn it on.

## Turn everything off

Turn off the AI connection in Task Manager TM and no AI tool can connect.
