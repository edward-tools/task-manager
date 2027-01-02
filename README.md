# 工作管理員 TM

[![ci](https://github.com/edward-tools/task-manager/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/edward-tools/task-manager/actions/workflows/ci.yml)

**繁體中文** · [English](README.en.md)

自己做的 Windows 工作管理員，用 Rust 寫（畫面用 [GPUI](https://github.com/zed-industries/zed)）。

畫面有繁體中文和英文兩種，安裝時選，之後在設定頁切換；免安裝版第一次開啟會問。

![處理程序頁](docs/images/processes.png)

![操作示範：處理程序排序，再到 24 小時的圖點某一刻看當時誰最忙](docs/images/demo-zh.gif)

## 比內建的多了什麼

- **連線與連接埠**：哪個程式開著哪個埠、連到哪裡；Docker 開的埠會寫出容器名稱。
- **30 天紀錄**：內建的圖只看得到最近 60 秒，這裡可以往回看 30 天；在圖上點某一刻，看當時誰用最多 CPU、記憶體、磁碟、網路或 GPU，可以匯出（磁碟、網路與 GPU 的排行從 1.1.1 才開始記）；睡眠的時段有底色；滑鼠移到空白的地方，會說明是關機還是程式沒開，判斷不出來就寫「沒有紀錄」。
- **事件時間軸**：歷史圖上標出當機、磁碟、顯示卡、記憶體、硬體、程式、服務、Windows 更新、安裝移除、開關機事件和 AI 動作（含檔案總管 FM 的），點一下看當時誰最忙（資料來自 Windows 事件記錄、AI 動作紀錄與資安提醒，不需要系統管理員；同一時間發生不代表誰造成誰）。
- **跟檔案總管 FM 互相跳轉**（需要檔案總管 FM 1.6.0 以上）：右鍵「用檔案總管 FM 打開所在資料夾」；FM 遇到檔案被占用時可以跳過來選好那個程式。
- **嚴重事件提醒**（預設開，可關）：藍屏或不正常關機、磁碟錯誤、硬體錯誤、某個程式一直當掉。
- **整理剛才發生什麼**、**出事自動存證**：把一段時間的事排成一頁；出事時存下前後有的用量紀錄與最忙的程式。
- **資安提醒**：看到不尋常的狀況時提一下（系統程式的名稱出現在不該在的位置、防護被關掉、Defender 抓到東西、Windows 太久沒更新等），寫看到什麼、為什麼值得看。只提醒，不擋；不是防毒，不掃描檔案；可以整個關掉。
- **磁碟剩餘空間與溫度**、**CPU 瓦數、限速與每顆核心的速度**：不裝驅動程式，讀不到就顯示「—」。
- **誰占用檔案**：檔案刪不掉時，看是哪個程式開著。
- **AI 留下的背景程式**：AI 工具（Claude、Codex、Gemini CLI、Cursor 等）開出來、主程式已結束或很久沒動的程式，一次列出來，選好再結束。
- **誰讓電腦不能睡眠**：列出是哪個程式或驅動程式、理由是什麼。
- **電腦為什麼慢**：記憶體、CPU 或磁碟吃緊時，畫面上方直接寫出原因與用最多的程式。
- **單一程式的曲線**：看一個程式最近的用量，可以釘在清單最上面。
- **檢查數位簽章**：簽章驗證通過的程式，發行者前面打勾。檢查時不連網。
- **這是怎麼啟動的**：看一個程式的上層程式、所屬服務、可能對應的啟動項目與排程工作，還有最近的當掉紀錄。
- **在背景時一律使用效率模式**：選好的程式切到背景時，嘗試讓它省電，切回來再嘗試還原（Windows 不讓改的程式沒有效果，也可能還原不了）。
- **電池**：電量、充電或放電瓦數、剩餘時間與循環次數（有電池的電腦才有）。
- **提醒與小視窗**：CPU、記憶體用量超過你設的門檻，或磁碟空間快用完時通知；過去 30 天的提醒查得到。某一個程式用太多時，可以直接在提醒上結束它，或選「這個程式別再提醒」。
- **匯出 CSV**、複製名稱、路徑與命令列、按住 Ctrl 讓數字停住。
- **繁體中文與英文介面**：選了立刻生效。
- **給 AI 工具用的本機介面**（命令列與 MCP）：預設關閉，自己打開才有。看下面「[AI 可以做到哪些事](#ai-可以做到哪些事)」。

![效能頁](docs/images/performance-cpu.png)

程式不會自己連外：沒有更新檢查、沒有回報資料。你自己接上 AI 工具時，查到的資料會交給那個工具（見下面）。

## AI 可以做到哪些事

`tm-ai.exe` 讓 Claude Code、Codex、Antigravity 這類 AI 工具，經由你正在用的工作管理員查看這台電腦、做你要求的動作。預設關閉；在程式裡打開「AI 連線」才有，而且工作管理員要開著。

你可以直接這樣說：

- 「電腦好慢，誰在吃 CPU？」「記憶體被誰用掉？」
- 「昨天下午三點電腦在忙什麼？」
- 「昨天晚上電腦怎麼了？」
- 「8080 被誰占用？」「這個檔案為什麼刪不掉？」
- 「開機會自動啟動哪些程式？把某某關掉。」
- 「把那個程式結束掉」「重新啟動某某服務」

### MCP 工具

MCP 是讓 AI 直接呼叫程式功能的標準接法。

| 工具 | 做什麼 |
|---|---|
| `processes`、`process` | 列出程式（照 CPU、記憶體等排序、用名稱找）；列出 AI 工具留下的背景程式（`ai_left`）；看一個程式的詳細資料；你正在看或釘住它的曲線時，也附上曲線 |
| `performance` | CPU、記憶體、磁碟、網路、GPU、NPU 現在的狀態 |
| `history` | 過去 30 天的用量、當時最忙的程式與那段時間的提醒 |
| `overview` | 一次看完現況：用量、最忙的程式、近 10 分鐘走勢、高峰、24 小時內最新的事件（最多 15 筆）與安全提醒 |
| `events` | 事件時間軸：當機、磁碟、程式、服務、更新、安裝移除、開關機等 Windows 事件與 AI 動作；讀出事存證 |
| `report` | 整理一段時間發生了什麼（不判斷原因） |
| `security` | 現在「值得看一下」的清單（只能看） |
| `ports` | 哪個程式開著哪個連接埠、連到哪裡；Docker 的附容器名稱 |
| `who_locks` | 哪些程式正開著某個檔案 |
| `services`、`startup` | 服務清單；開機啟動項目 |
| `end_process` | 結束程式 |
| `set_priority` | 改優先順序 |
| `service_control` | 啟動、停止、重新啟動服務 |
| `startup_set` | 啟用或停用開機啟動項目（有些市集應用程式改不了，會打開 Windows 的啟動設定讓你自己切換） |
| `job` | 查動作的結果（可以等到做完再回） |

查詢類的工具可以帶選填的 `fields`，只回要的欄位（`report`、`job` 沒有）。

另有兩個現成問法（MCP 提示）：「電腦很慢」與「這個刪不掉」；在 Claude Code 打 `/mcp__tm__slow_computer`、`/mcp__tm__cannot_delete`（`tm` 是你加 MCP 時取的名字）。

會改東西的只有 `end_process`、`set_priority`、`service_control`、`startup_set` 四個，其他都只是查看。

打開「AI 連線」之後，設定頁可以分開決定 AI 能做什麼：

| 開關 | 包含 | 關掉之後 |
|---|---|---|
| 看電腦狀況 | 查程式、效能、紀錄、事件、出事存證、資安提醒、連接埠、服務、啟動項目 | 不能單獨關 |
| 結束程式、改優先順序 | `end_process`、`set_priority` | AI 只能看 |
| 控制服務 | `service_control` | AI 只能看 |
| 改啟動項目 | `startup_set` | AI 只能看 |
| 給 AI 看命令列與視窗標題 | 那兩種欄位 | 回「使用者沒有開放」 |

預設全部開放。那四個動作什麼時候會問你：

- **「AI 要改東西時先問我」全新安裝預設打開**：每次都要你在畫面上同意。從舊版升級的人維持原本的設定。
- **關掉它**，一般動作就不會跳視窗，AI 呼叫了就做。「你開口才做」是寫在說明裡、要求 AI 遵守的規則。
- **需要系統管理員權限時**，Windows 會跳確認視窗。工作管理員本來就以系統管理員身分開著，或 AI 這邊剛才已經同意過、提權小程式還沒結束，就不會再跳。你自己在畫面上同意過的那一次不算，AI 要用時 Windows 會另外問。小程式連續 5 分鐘沒事做會自己結束；關掉 AI 連線時，AI 這邊的也一起收回。
- **結束系統關鍵程式、改它的優先順序，或把任何程式設成「即時」**，一定要你在工作管理員的畫面上同意。

做不到的：讀別的程式的記憶體、建立傾印檔、幫你開啟程式、改其他 Windows 設定。

查到的資料會交給你接的 AI 工具，用雲端模型的話，可能會送到它的服務。裡面有程式名稱、路徑、命令列、視窗標題、Windows 使用者名稱、連線位址與 Windows 事件原文（事件原文不遮）。命令列裡看得出是密碼或金鑰的值會遮成 `***`，但不保證全部認得出來。

### 範例

回覆的說法依你用的 AI 而不同，程式名稱與數字只是示範。

**找出電腦慢的原因，關掉它**

> 你：電腦好慢，看看是誰，幫我關掉。
>
> AI：（`processes`）最忙的是「影片轉檔」，用了 62% CPU、3.1 GB 記憶體。結束它的話，沒存檔的內容會不見。要關嗎？
>
> 你：關掉。
>
> AI：（`end_process`，再用 `performance` 看一次）已經結束，整台電腦的 CPU 現在是 8%。

**連接埠被占用**

> 你：我的網站起不來，說 8080 被占用。
>
> AI：（`ports`，port 8080）是 node.exe（PID 1234）在聽這個埠。（`process`）它的命令列是 node D:\work\old-site\server.js。

**查過去的狀況**

> 你：昨天下午三點電腦卡了一下，那時候在忙什麼？
>
> AI：（`history`，查 14:50 到 15:20）15:02 那一分鐘 CPU 平均 97%，用最多的是備份程式，磁碟寫入每秒 480 MB。15:10 之後降回平常的程度。

**檔案刪不掉**

> 你：D:\work\report.xlsx 刪不掉。
>
> AI：（`who_locks`）Excel 正開著這個檔案。先存檔、關掉那個活頁簿，再刪一次看看。

**重新啟動服務**

> 你：印表機沒反應，重新啟動列印服務。
>
> AI：（`services` 找到 Spooler → `service_control` restart）正在等結果。如果 Windows 跳出確認視窗，請在那裡回答。
>
> AI：（`job` 查到 `done`）已經重新啟動。

**沒有 MCP，用命令列**

```powershell
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$tm = "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe"
& $tm processes --sort memory --limit 5
& $tm ports --port 8080 --listening true
& $tm history --minutes 60
```

回覆是一行 JSON，成功是 `{"data":…}`，失敗是 `{"error":{"code":"…","message":"…"}}`。會改東西的指令還要看 `data.job.status`：`done` 才是做完了，`failed` 的原因在 `data.job.error`。

### 接上去

先正常打開工作管理員（不要加 `--demo`），打開「AI 連線」。

MCP（以 Claude Code 為例，在 PowerShell 執行）：

```powershell
claude mcp add --scope user tm -- "$env:LOCALAPPDATA\Programs\TaskManagerTm\tm-ai.exe" mcp
```

上面是用安裝檔裝好的位置。免安裝版換成你解壓縮的位置；自己編譯的換成 `target\release\tm-ai.exe` 的完整路徑，用這一行查：`(Resolve-Path .\target\release\tm-ai.exe).Path`。`tm-ai` 沒有加進 `PATH`，都要用完整路徑。Codex、Antigravity 的做法在 [agent/安裝到AI工具.md](agent/安裝到AI工具.md)（[英文版](agent/install-for-ai-tools.md)）。

**技能檔（skill）** [agent/SKILL.md](agent/SKILL.md) 讓 AI 知道什麼時候該用、結果怎麼讀；沒有接 MCP 時，它也會教 AI 改用命令列，例如 `tm-ai processes --sort memory --limit 5`。每個工具的參數、輸出與錯誤代碼在 [agent/AGENT-GUIDE.md](agent/AGENT-GUIDE.md)。兩份都有英文版（[agent/en/SKILL.md](agent/en/SKILL.md)、[agent/en/AGENT-GUIDE.md](agent/en/AGENT-GUIDE.md)）；回給 AI 工具的文字跟著畫面語言。

## 安裝

1. 到 [Releases](https://github.com/edward-tools/task-manager/releases) 下載 `.msi`。
2. 照下面「[怎麼驗證安裝檔](#怎麼驗證安裝檔)」核對，通過才往下裝。
3. 點兩下安裝，選語言。支援 Windows 10、11（x64），只裝給目前的使用者，不需要系統管理員。

不想安裝就下載 `-portable.zip`，整個資料夾解壓縮後執行 `tm.exe`。

安裝檔**沒有數位簽章**，所以 Windows 可能顯示「已保護您的電腦」。

用法在[使用說明](docs/安裝與使用說明.html)（[英文版](docs/user-guide.html)；下載後用瀏覽器打開，裝好後在程式裡按 F1 也看得到）。這個程式會列舉與結束行程，公司的資安軟體可能會問，給 IT 看的說明在 [docs/給IT的說明.md](docs/給IT的說明.md)。

## 怎麼驗證安裝檔

從 1.1.3 起，發佈頁上的 `.msi` 與 `-portable.zip` 是 GitHub 的機器從這裡的原始碼編譯的，並附有「來源證明」。裝好 [GitHub CLI](https://cli.github.com/)、用 `gh auth login` 登入後，在下載的資料夾開 PowerShell（把 `1.3.0` 換成你下載的版本）：

```powershell
gh attestation verify .\task-manager-tm-1.3.0-x64.msi --repo edward-tools/task-manager --signer-workflow edward-tools/task-manager/.github/workflows/release.yml --source-ref refs/tags/v1.3.0 --deny-self-hosted-runners
```

顯示驗證成功，代表這個檔案是這個專案的發佈流程從標籤 `v1.3.0` 的原始碼編出來的，之後沒有被改過。失敗就不要安裝。

它證明的是「檔案從哪裡來」，不代表程式沒有問題，也不是 Windows 的數位簽章，所以安裝時仍可能顯示「已保護您的電腦」。

不想裝 GitHub CLI，可以只核對 SHA-256（跟同一頁的 `SHA256SUMS.txt` 比對，只能確認下載過程沒有壞掉，不能證明檔案從哪裡來）：

```powershell
Get-FileHash .\task-manager-tm-1.3.0-x64.msi
```

## 自己編譯

需要 Windows x64、Rust（`x86_64-pc-windows-msvc`）與 Visual Studio Build Tools 的 C++ 工具。

```
cargo build --release --locked
target\release\tm.exe --demo
```

`--demo` 用示範資料與假動作：結束工作、服務、啟動項目都是假的。設定還是會存，想分開就再加 `--config-dir <資料夾>`。其他啟動參數見 `tm.exe /?`。

| crate | 是什麼 |
|---|---|
| `tm-core` | 規則與狀態，不呼叫 Windows |
| `tm-win` | Windows 層：取樣、動作、系統匣、提權小程式的用戶端 |
| `tm-app` | 畫面，產出 `tm.exe` |
| `tm-admin` | 提權小程式 `tm-admin.exe` |
| `tm-dump` | 傾印檔 `tm-dump.exe` |
| `tm-ai` | 給 AI 工具的介面 `tm-ai.exe`（命令列與 MCP） |

測試：

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

標 `#[ignore]` 的測試會呼叫真的系統服務或只供手動使用，不要整批開。

打包：

```
powershell -File tools\build-release.ps1
```

輸出在 `target\release-out\`。MSI 由 `tools\mkmsi\` 產生，不需要另外裝打包工具。打包要在至少有一筆提交的 git 專案裡跑。套件授權頁用 `pwsh tools\licenses.ps1` 重產（需要 Python）。兩份手冊：先用 `python tools\manual-patched-exe.py` 編出截圖專用的程式，再用 `tools\manual-shots.ps1 -Lang zh`、`-Lang en` 截圖、`tools\manual-build.py` 組成網頁（需要 Python 與 Pillow）。

## 更新內容

每一版改了什麼在 [CHANGELOG.md](CHANGELOG.md)。

## 授權

[MIT](LICENSE)。用到的開放原始碼套件與授權全文在 [docs/THIRD-PARTY-LICENSES.html](docs/THIRD-PARTY-LICENSES.html)。
