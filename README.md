# 工作管理員 TM

自己做的 Windows 工作管理員，用 Rust 寫（畫面用 [GPUI](https://github.com/zed-industries/zed)）。

*A Task Manager for Windows written in Rust. The interface and documentation are in Traditional Chinese.*

![處理程序頁](docs/images/processes.png)

## 比內建的多了什麼

- **連線與連接埠**：哪個程式開著哪個埠、連到哪裡。
- **30 天紀錄**：在圖上點某一刻，看當時誰最忙；電腦睡眠、關機、程式沒開的時段分得出來。
- **磁碟剩餘空間與溫度**、**CPU 瓦數、限速與每顆核心的速度**：不裝驅動程式，讀不到就顯示「—」。
- **誰占用檔案**：檔案刪不掉時，看是哪個程式開著。
- **誰讓電腦不能睡眠**：列出是哪個程式或驅動程式、理由是什麼。
- **提醒與小視窗**：CPU、記憶體、磁碟空間超過你設的門檻時通知。
- **匯出 CSV**、複製名稱、路徑與命令列、按住 Ctrl 讓數字停住。
- **給 AI 工具用的本機介面**（命令列與 MCP）：預設關閉，自己打開才有。

![效能頁](docs/images/performance-cpu.png)

程式不會自己連外：沒有更新檢查、沒有回報資料。

## 安裝

安裝檔從 1.1.1 開始放在 [Releases](https://github.com/edward-tools/task-manager/releases)；在那之前請照下面自己編譯。支援 Windows 10、11（x64），只裝給目前的使用者，不需要系統管理員。安裝檔沒有數位簽章，裝之前先核對發佈頁上的 SHA-256。

用法在[使用說明](docs/安裝與使用說明.html)（下載後用瀏覽器打開；裝好後在程式裡按 F1 也看得到）。這個程式會列舉與結束行程，公司的資安軟體可能會問，給 IT 看的說明在 [docs/給IT的說明.md](docs/給IT的說明.md)。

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

輸出在 `target\release-out\`。MSI 由 `tools\mkmsi\` 產生，不需要另外裝打包工具。打包要在至少有一筆提交的 git 專案裡跑。套件授權頁用 `pwsh tools\licenses.ps1` 重產（需要 Python），手冊用 `tools\manual-shots.ps1` 與 `tools\manual-build.py`（需要 Python 與 Pillow）。

## 給 AI 工具

接 Claude Code、Codex 等工具的做法在 [agent/安裝到AI工具.md](agent/安裝到AI工具.md)。

## 授權

[MIT](LICENSE)。用到的開放原始碼套件與授權全文在 [docs/THIRD-PARTY-LICENSES.html](docs/THIRD-PARTY-LICENSES.html)。
