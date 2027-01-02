# 把工作管理員接到 AI 工具

AI 工具接上之後，可以看這台電腦哪些程式最忙、CPU／記憶體／磁碟／網路／GPU 的狀態與過去 30 天的紀錄、誰占用連接埠或檔案、服務與開機啟動項目；你要求時也可以結束程式、改優先順序、啟停服務、停用啟動項目。系統關鍵程式與即時（`realtime`）優先順序要你在工作管理員的畫面上確認；需要系統管理員權限時，Windows 的確認視窗要你自己按。

AI 要系統管理員權限時，Windows **另外問你一次**，不沿用你在工作管理員畫面上按過的；同意後提權小程式還沒結束（閒置 5 分鐘才會結束）的期間不再問。只有工作管理員（`tm.exe`）本身以系統管理員身分開著時，AI 要求的動作不會跳 Windows 的確認視窗；系統關鍵程式與 `realtime` 仍要你在工作管理員的畫面上同意。

想每次都自己確認，在設定打開「AI 要改東西時先問我」：AI 要結束程式、改優先順序、啟停服務、改啟動項目，每次都要你在工作管理員的畫面上同意。全新安裝預設打開；升級的人維持原本的設定。關掉之後，你開放的一般動作 AI 一要求就會做，不會再問。

「AI 連線」打開後還可以分別關掉「結束程式、改優先順序」「控制服務」「改啟動項目」「給 AI 看命令列與視窗標題」，預設都開放。看電腦狀況則是連線打開就有。

在 Windows 的確認視窗同意過一次系統管理員權限之後，提權小程式 `tm-admin.exe` 會留著，**連續 5 分鐘沒有要做的事就自己結束**（工作管理員 TM 關掉時也結束）。它還在的期間，同一邊需要系統管理員權限的動作**不會再跳 Windows 的確認視窗**（畫面上的動作和 AI 的動作分開算，各問各的）；結束後再需要時會再問一次。想馬上收回，按畫面上的「立刻收回」；工作管理員 TM 本身就是用系統管理員身分開的，要關掉它才會收回。

注意：程式名稱、路徑、命令列與視窗標題會送進 AI 工具。查到的資料會交給你接的 AI 工具；工具用雲端模型的話會送到它的服務。命令列裡看得出是密碼或金鑰的值會換成 `***`，但不保證全部認得出來。

`tm-ai` 回給 AI 工具的文字（工具說明、訊息、錯誤）跟著工作管理員的語言（繁體中文或英文），工具名稱、欄位與代碼兩種語言相同。切換語言後下一次呼叫就用新語言；工具清單要 AI 工具重新連線才更新。英文版的技能檔與 Agent 說明在 `agent\en\`。

## 先在工作管理員打開

打開工作管理員 TM 的「AI 連線」。關著的時候任何 AI 工具都連不到。用 AI 工具時工作管理員要開著（最小化、收進系統匣都可以）。

## 兩種接法

- **MCP**：建議。AI 直接看到全部工具。
- **技能檔**（`SKILL.md`）：讓 AI 知道什麼時候該用，沒有接 MCP 時改跑命令列。可以跟 MCP 一起裝。

下面的設定檔都由你自己改，工作管理員與 `tm-ai` 不會替你改。安裝位置是 `%LOCALAPPDATA%\Programs\TaskManagerTm\`，附的說明在它底下的 `agent\`。指令在 PowerShell 執行。

用免安裝版時，下面指令裡的 `$env:LOCALAPPDATA\Programs\TaskManagerTm` 要換成你解壓縮的資料夾。

自己編輯設定檔時要填完整路徑，用這一行查：

```powershell
(Get-Item "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe").FullName
```

## Claude Code

接上：

```powershell
claude mcp add --scope user tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

拿掉：`claude mcp remove tm --scope user`

技能檔：

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\.claude\skills\task-manager-tm"
Copy-Item "$env:LOCALAPPDATA\Programs\TaskManagerTm\agent\SKILL.md" "$env:USERPROFILE\.claude\skills\task-manager-tm\"
```

## Codex

接上：

```powershell
codex mcp add tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

拿掉：`codex mcp remove tm`

技能檔：

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\.agents\skills\task-manager-tm"
Copy-Item "$env:LOCALAPPDATA\Programs\TaskManagerTm\agent\SKILL.md" "$env:USERPROFILE\.agents\skills\task-manager-tm\"
```

Codex CLI 0.176.0 起，技能清單預設只給名稱、不給說明。要讓它依說明自動使用，在 `%USERPROFILE%\.codex\config.toml` 加上下面這段（已經有 `[features]` 就只加那一行）；不改也可以直接說「用 task-manager-tm 技能」。

```toml
[features]
omit_skill_descriptions = false
```

Codex 的沙盒可能讓命令列連不到工作管理員（回 `not_running`），請用 MCP。

## Antigravity（agy）

接上：

```powershell
agy mcp add tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

拿掉：`agy mcp remove tm`

技能檔的資料夾跟上面 Codex 那節一樣：已經照那節複製過就不用再複製；沒裝 Codex 的人，照那節的指令複製一次。

用 `agy -p` 這種不能互動的跑法時，要在 `%USERPROFILE%\.gemini\antigravity-cli\settings.json` 的 `permissions.allow` 加上 `mcp(tm/*)`。這等於讓 Antigravity 不再先問你，就能要求結束程式、停服務；只在需要時加。工作管理員自己的確認不受影響：系統關鍵程式、`realtime`，以及打開「AI 要改東西時先問我」之後的動作，仍要你在畫面上同意。

## 其他支援 MCP 的工具

加一個標準輸入輸出（stdio）的 MCP 伺服器：名稱 `tm`、指令是 `tm-ai.exe` 的完整路徑、參數 `mcp`。不支援 MCP、但能跑指令的工具，把 `tm-ai.exe guide` 印出的說明給它。

## 能做的事

<!-- tools -->
| 工具 | 命令列 |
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

## 錯誤代碼

<!-- errors -->
| 代碼 | 意思與下一步 |
|---|---|
| `not_running` | 工作管理員 TM 沒有開。請使用者打開它。 |
| `ai_off` | 「AI 連線」沒有打開。請使用者在工作管理員 TM 打開。 |
| `busy` | 忙碌中或超過時間。等幾秒再試一次。 |
| `bad_request` | 參數缺少或不對。照 message 修正參數。 |
| `not_found` | 找不到指定的服務、啟動項目、檔案或工作。先用查詢工具重新取得。 |
| `gone` | 那個程式已經結束。不用再做。 |
| `replaced` | 這個 PID 現在是別的程式，沒有動它。重新用 processes 查。 |
| `needs_admin` | 需要系統管理員權限而沒有拿到。請使用者自己處理。 |
| `user_declined` | 使用者按了否或沒有回應，什麼都沒改。不要重做，先問使用者。 |
| `denied` | Windows 不允許（受保護的程式或系統擋下）。 |
| `unsupported` | 這個項目或這台電腦不支援。 |
| `failed` | 其他失敗，原因在 message。 |
<!-- /errors -->

## 全部關掉

在工作管理員關掉「AI 連線」，任何 AI 工具就都連不到了。
