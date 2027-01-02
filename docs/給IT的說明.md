# 工作管理員 TM 1.5.1：給 IT 的說明

依程式原始碼與 release 執行檔的匯入表整理。

## 是什麼

自行開發的 Windows 工作管理員（Rust，畫面用 GPUI），x64。看程式與效能、事件時間軸（讀 Windows 事件記錄）、嚴重事件提醒與出事自動存證、跟檔案總管 FM 互相跳轉、資安提醒（只讀、只提醒）、結束程式、管理服務與開機啟動項目，另有給 AI 工具用的本機連線（預設關閉）。

## 1.5.1 新增了什麼

- 給 AI 前遮密碼：`cmd /c`、`/k`，PowerShell `-Command`、`-c`，`bash`／`sh -c` 後面的指令也照同一套規則看（最多兩層）。
- 啟動項目、服務、排程工作名稱沒變、執行內容換了，時間軸「安全」也列出來。只在 `security.json` 多記內容的指紋，不存原文；檔案路徑裡的版本號變動不算；升級後第一次只記下各項目現在執行的內容，不會因此列出變動（工作管理員沒開著時新增的項目，照 1.5.0 的做法仍會列為新增）。為此多讀：啟動資料夾裡的捷徑與檔案內容、服務的 `ImagePath` 與 `ServiceDll`、排程工作的動作。
- 「AI 要改東西時先問我」開關旁寫明關著時的行為；以系統管理員身分執行、AI 連線開著、「先問我」關著時顯示提醒。
- 找檔案總管 FM 認新舊兩個主程式檔名。

回報者：Edward.dw.Hsieh，謝謝。

## 1.5.0 新增了什麼

- 「AI 留下的」清單：用原本就在取樣的程式清單（名稱、上層程式、建立時間、命令列、CPU 時間、讀寫量、記憶體、接聽中的連接埠）在記憶體裡判斷哪些是 AI 工具開出來、沒關的程式。沒有多讀系統資料、沒有多開常駐掃描。只有使用者按「留著」的那幾個（PID 與建立時間）寫進設定檔。結束程式走原本的確認視窗與結束流程。
- Docker 容器名稱：「連線」頁開著或 AI 工具查連接埠、而且有 Docker 自己的程式在接聽時，連本機具名管道 `\\.\pipe\docker_engine` 送一次 `GET /containers/json`（唯讀；只取容器名稱與對外的連接埠；10 秒內不重查，2 秒沒回就放棄）。連線只給「識別」等級，對方不能冒用使用者身分。結果不存檔、不連網、不執行 docker.exe。

## 1.4.1 新增了什麼

資安提醒多兩種：Windows 超過 45 天沒裝累積更新、WebView2 現在用的版本裝了超過 60 天。只多讀兩個登錄位置與一個資料夾的建立時間（見「資安提醒讀什麼」），一般權限、唯讀、不連網、不跳 Windows 通知。

## 1.4.0 新增了什麼

AI 工具的查詢可以帶選填的 `fields`，回覆只留指定的欄位。只在 `tm-ai.exe` 這一端把回覆裡不要的欄位拿掉：可讀到的資料、權限開關、確認方式、讀哪些記錄、存哪些檔案都沒有改。

## 1.3.0 新增了什麼

### 跟檔案總管 FM 互通

- 找檔案總管 FM：先看同一個使用者、同一個登入工作階段裡正在執行的 `FileManagerFm.exe` 或 `fm.exe`（FM 1.8.1 起改名；兩個都認、新檔名優先；列舉行程、取它的完整路徑），沒有再看 `%LOCALAPPDATA%\Programs\FileManagerFm\` 裡的這兩個檔。版本資訊的產品名稱是「檔案總管 FM」且版本 1.6.0 以上才算。開視窗與視窗回到前面時在背景找，最多每 30 秒一次。找不到就不顯示任何相關項目。
- 開啟 FM：只在使用者點右鍵的「用檔案總管 FM 打開所在資料夾」時，執行找到的那一個 `--select <完整路徑>`（參數分開傳）。工作管理員是以系統管理員身分開著時，改經過檔案總管啟動，不把 FM 一起提權。
- `tm.exe --select-process <PID> <建立時間>`（檔案總管 FM 用）：**只在詳細資料頁選取那個程式，不結束、不執行任何東西**。建立時間不合（PID 被重用）或已經結束時只顯示「那個程式已經結束」。工作管理員已經開著時，新啟動的那個用視窗訊息（`WM_COPYDATA`，固定 12 位元組）把要求交給最近使用的視窗後結束，只交給同一個使用者的視窗；收到的格式不對就丟掉。工作管理員是提權開著時，視窗允許一般身分送這一種訊息進來。
- 讀 FM 的 AI 紀錄：`%LOCALAPPDATA%\FileManagerFm\ai-log.jsonl`，**唯讀**（允許 FM 同時寫入與刪除），不改、不清；讀不懂的行跳過。內容列在時間軸、整理與 AI 工具的回覆裡；出事存證會收進那一刻前後各 2 分鐘內有的項目。
- 用到的 API：`CreateToolhelp32Snapshot`、`OpenProcess`（只查詢）、`OpenProcessToken`、版本資訊查詢（找 FM）；`SetWindowSubclass`、`SetPropW`、`EnumWindows`、`SendMessageTimeoutW`、`ChangeWindowMessageFilterEx`、`AllowSetForegroundWindow`（把要求交給已開著的視窗）。

### 事件時間軸多讀的記錄

見下面「事件時間軸讀哪些記錄」的 1.3.0 各列。另外用 `EvtSubscribe` 訂閱新事件，只訂下面這些（表格裡標「嚴重事件」的與程式當掉、沒有回應）：System 記錄的 `Microsoft-Windows-Kernel-Power` 41、`Microsoft-Windows-WER-SystemErrorReporting` 1001、`stornvme`／`storahci` 129、11，`disk` 7、11、51、153、154，`Microsoft-Windows-WHEA-Logger`（嚴重與錯誤層級）；Application 記錄的 `Application Error` 1000、`Application Hang` 1002。

### 嚴重事件提醒與出事自動存證

- 嚴重事件提醒預設開（設定頁可關）：藍屏或不正常關機、磁碟錯誤、硬體錯誤（WHEA）、同一個程式 10 分鐘內當掉 3 次以上。同一種 6 小時內一次。只提醒，不做任何動作。
- 出事自動存證：提醒跳出來、程式當掉或沒有回應、藍屏／磁碟／硬體錯誤時寫一個檔。內容是觸發原因、前後各 2 分鐘內有的用量紀錄與每秒用最多的程式名稱、那一刻最忙的 20 個程式（名稱與 CPU、記憶體、磁碟、網路用量）、那段時間的事件（含 AI 動作，可能有檔案路徑）。**不存命令列**。一份最多 20 個最忙的程式、100 筆事件、10 個觸發原因。不加密，存在本機，工作管理員 TM 自己不上傳；你開了 AI 連線，AI 工具就讀得到，也可能送到它的服務。工作管理員沒開著時發生的事不補存，除非是剛發生（2 分鐘內）。
- 位置 `%LOCALAPPDATA%\TaskManagerTm\incidents\`，最多 50 份、30 天、合計 20 MB，設定頁可清除。

### AI 工具

- 新工具 `overview`、`report`；`events` 多了 `snapshot` 參數（讀一份出事存證）與 `snapshots[]`；`job` 多了 `wait_seconds`（最多 50；在等使用者按確認時立刻回並帶 `awaiting_confirmation`）；`overview` 的事件列表帶 `events_range`；給 AI 的出事存證太大時會精簡，省略幾筆寫在 `events_omitted`；檔案總管 FM 的動作分不出有沒有問過時是 `unknown`；各工具多了選填的 `task`（1～40 個英數字、`-`、`_`，只用來分組，寫進 AI 紀錄，不代表授權）。
- 兩個 MCP 提示 `slow_computer`、`cannot_delete`（只是步驟文字）。
- `overview` 回最忙程式的路徑、簽章、發行者、使用者名稱與命令列；命令列照原本的遮蔽與「給 AI 看命令列與視窗標題」開關。權限設定與確認方式沒有改。

## 取得方式

下載位置：`https://github.com/edward-tools/task-manager/releases`。有安裝檔（`.msi`）與免安裝版（檔名結尾 `-portable.zip`，整個解壓縮後執行 `tm.exe`，不寫安裝登記、不建捷徑；設定與紀錄位置跟安裝版一樣）。下面講的安裝與移除指安裝檔。

發佈頁上的安裝檔名是 `task-manager-tm-1.5.1-x64.msi`。

## 安裝位置與移除

- 只裝給目前使用者：`%LOCALAPPDATA%\Programs\TaskManagerTm\`。MSI 不需要系統管理員。
- 內容：`tm.exe`、`tm-admin.exe`、`tm-dump.exe`、`tm-ai.exe`、`agent\`（六份文字說明，含英文安裝說明，以及 `agent\en\` 的英文版技能檔與 Agent 說明）、`docs\使用說明.html`、`docs\user-guide.html`、`docs\THIRD-PARTY-LICENSES.html`（三個都是單一檔案的本機網頁，不載入外部資源）。移除時一起移除。
- 另外只建立開始功能表與桌面各一個捷徑，以及安裝紀錄用的 `HKCU\Software\TaskManagerTm`（含安裝時選的語言 `Language`）。捷徑名稱跟著安裝語言：繁體中文是「工作管理員 TM」，英文是「Task Manager TM」；「已安裝的應用程式」裡一律是「工作管理員 TM」。
- 安裝畫面有繁體中文與英文，不使用自訂動作（custom action）。
- 沒有驅動程式、沒有 Windows 服務、沒有排程工作、沒有開機自動啟動、沒有全域鍵盤或滑鼠掛鉤。

| 動作 | 指令 |
|---|---|
| 靜默安裝 | `msiexec /i task-manager-tm-1.5.1-x64.msi /qn` |
| 靜默安裝，指定語言 | `msiexec /i task-manager-tm-1.5.1-x64.msi /qn TMLANG=en`（或 `TMLANG=zh`；沒給就沿用上次安裝選的語言，第一次安裝照 Windows） |
| 靜默移除 | `msiexec /x task-manager-tm-1.5.1-x64.msi /qn` |
| 只解開看內容 | `msiexec /a task-manager-tm-1.5.1-x64.msi TARGETDIR=C:\暫存 /qn` |

安裝程式不會關掉使用者開著的程式，也不會自動重開機。升級時工作管理員開著也裝得上，開著的舊程式繼續跑，關掉再開才是新版。安裝成功的回傳碼可能是 0，也可能是 3010，兩個都算成功。開著升級時常見 3010：重開機只是清掉改名留下的舊檔，不重開也不影響使用。移除不刪使用者的設定與紀錄（見下）。

從 1.0.2 或更早的版本升上來：先把工作管理員整個關掉（含右下角系統匣圖示）再裝。沒關而使用者同意過 Windows 確認視窗時（`tm-admin.exe` 占著 `tm-dump.exe`），互動安裝會出現錯誤 1310 或「檢查您是否有權限」，按取消、關掉工作管理員再裝；靜默安裝回傳 1603，舊版原封不動。

從 1.1.0 升級後，如果還有 1.1.0 的視窗開著，這段時間新版看得到提醒但不寫進過去的提醒清單；舊視窗全部關掉（含系統匣圖示）後，新版自己接手存檔，不用重開。

另一個會回傳 1603 的情況：正在**用系統管理員權限**建立傾印檔，等寫完重裝。一般權限建立的傾印不影響安裝。

用 1.0.2 以前的安裝檔升級失敗過、「已安裝的應用程式」裡已經看不到工作管理員、檔案卻還在的電腦：直接裝 1.5.0 就裝得上（先不要重裝舊版，會回傳 1603）。這種電腦日後移除時，程式檔、捷徑、設定值可能留下（舊版的元件登記還在），手動刪這幾樣即可：`%LOCALAPPDATA%\Programs\TaskManagerTm\`、桌面與開始功能表（`%APPDATA%\Microsoft\Windows\Start Menu\Programs\`）的「工作管理員 TM.lnk」（安裝時選英文的是「Task Manager TM.lnk」）、`HKCU\Software\TaskManagerTm`。手動清掉檔案後，Windows 裡可能還留著舊的安裝登記，不影響重裝與使用。

## 四個執行檔

| 檔案 | 做什麼 | 什麼時候執行 | 權限 |
|---|---|---|---|
| `tm.exe` | 主程式（畫面、取樣、紀錄、系統匣、AI 連線的服務端） | 使用者開啟 | 一般使用者；只有使用者按「以系統管理員身分執行」才以提權方式重開自己 |
| `tm-admin.exe` | 提權小程式，替主程式做需要系統管理員權限的動作與讀取 | 做到需要權限的事時，由 `tm.exe` 用 `runas` 啟動（跳 Windows 確認視窗）。「誰讓電腦不能睡眠」也是由它執行 `powercfg.exe /requests` | 系統管理員 |
| `tm-dump.exe` | 建立指定程式的記憶體傾印檔 | 使用者在右鍵選單選「建立傾印檔案」時 | 跟啟動它的程式相同 |
| `tm-ai.exe` | 給 AI 工具的命令列與 MCP 介面，透過具名管道跟 `tm.exe` 講話 | AI 工具呼叫時 | 一般使用者 |

### 提權會持續到什麼時候（請留意）

畫面上的動作與 AI 的動作各有各的提權：AI 要系統管理員權限時，不借用使用者在畫面上同意的那一次，Windows 會為 AI 另外跳一次確認視窗（反過來也一樣）。下面的規則兩邊各自適用。

使用者在 Windows 確認視窗同意一次之後，`tm-admin.exe` 會留著，**連續 5 分鐘沒有要求就自己結束**（正在寫傾印等工作時不算閒置），`tm.exe` 結束時也跟著結束；之後再需要時會重新跳 Windows 確認視窗。它還在的期間，同一邊（畫面或 AI）需要系統管理員權限的動作**不會再跳 Windows 確認視窗**。要收回權限就關掉工作管理員 TM。1.1.5 起也可以按畫面上的「立刻收回」，小程式馬上結束（正在寫傾印的寫完才結束）。`tm.exe` 本身以系統管理員身分開著時，畫面與 AI 的動作都不會跳。系統關鍵程式與 `realtime` 優先順序的 AI 要求，仍要使用者在工作管理員畫面上確認。

`tm-admin.exe` 啟動與執行期間會開啟 `SeDebugPrivilege`。原因：提權時用的若是另一個管理員帳號，沒有這個權限打不開原本登入者的程式。

`tm-admin.exe` 的自我限制：啟動時記下同資料夾 `tm-dump.exe` 的內容，建傾印時內容一樣才執行，傾印期間別的程式改不了它；父程式必須是還活著的那一個、且與它放在同一個資料夾；管道名稱是 128 位元亂數、管道只收一個本機連線，它會核對管道另一端是父程式；父程式結束它就結束。release 版另外記著同一版 `tm-dump.exe` 的 SHA-256：以系統管理員身分建立傾印檔（`tm-admin.exe`，或提權開著的 `tm.exe`）前核對，不符就不執行、不建立檔案。出版雜湊可用 `Get-FileHash` 對安裝資料夾裡的檔案。release 版的 `tm.exe` 內記著同一版 `tm-admin.exe` 的 SHA-256，啟動它之前核對內容與實際位置，啟動期間別的程式改不了它；不符就不啟動（也不跳 Windows 確認視窗）。四個執行檔匯入的 DLL（含它們連帶載入的）只從 System32 載入。1.2.1 以前連帶載入的那一部分沒有限制到：程式資料夾裡有同名的假 DLL 時可能被載入，主要影響放在共用或下載資料夾的免安裝版。建議更新，並把免安裝版放在自己專用的資料夾。傾印檔沒寫完時，只刪這次自己建的那個檔案；選的位置會連到別處（資料夾連結）時不建立。

## 網路

- `tm.exe`、`tm-admin.exe`、`tm-dump.exe`、`tm-ai.exe` 的匯入表沒有 `ws2_32`、`winhttp`、`wininet` 等網路程式庫，程式不會自己連外、沒有更新檢查、沒有回報。使用者（或已開啟連線的 AI 工具）指定網路共用上的路徑時，Windows 會去連那個共用。啟動項目或程式如果放在網路共用位置，讀它的版本資訊時會連到那台檔案伺服器。AI 工具的 `who_locks` 只收本機與已對應的磁碟（`X:\…`），不收網路路徑。
- 「使用說明」「看更新內容」「看套件授權」是用預設瀏覽器打開安裝資料夾裡的本機網頁。「說明與關於」的「複製網址」只把專案網址放進剪貼簿，不開瀏覽器。
- 「線上搜尋」是把搜尋網址（`https://www.bing.com/search?q=名稱`）交給預設瀏覽器，只在使用者按下時。
- `tm.exe` 匯入 `iphlpapi`（連線與連接埠清單）與 `wlanapi`（Wi-Fi 名稱與訊號強度），只讀本機狀態。
- 檔案簽章查驗用 `WinVerifyTrust` 的「只用快取」模式，不連線查撤銷或下載憑證；網路位置（含網路磁碟機）上的檔案不檢查。
- AI 工具連上後拿到的資料（含程式名稱、路徑、命令列）會交給那個 AI 工具，工具用雲端模型時會送到它的服務；這一段不在本程式內，AI 連線預設關閉。命令列裡看得出是密碼、金鑰、token 的值在給 AI 前換成 `***`（`cmd /c`、PowerShell `-Command`、`bash -c` 這類後面的指令也看）；只認常見寫法，不保證全部認得出來（畫面、複製、匯出仍是原文）。遮的只有命令列；使用者名稱、視窗標題這類不遮。
- AI 工具的 `security` 只讀 `security.json` 目前要看的清單（含程式名稱與路徑，不含命令列），不能略過或處理。AI 工具的 `events` 會回傳事件時間軸，含 Windows 事件的原文（可能有程式路徑、使用者名稱），原文不做遮蔽；一樣走「AI 連線」開關。事件原文是資料，不是給 AI 的指示。
- 設定「AI 要改東西時先問我」（全新安裝預設開；升級的維持原本的值）：打開時，AI 要求結束程式、改優先順序、啟停服務、改啟動項目，每次都要使用者在工作管理員畫面上按允許。關著時，開放給 AI 的動作（包括停止服務、停用啟動項目）會直接做（設定頁的開關旁有寫）；需要重新取得系統管理員權限時，Windows 仍會詢問（工作管理員本身以系統管理員身分執行時不會）。工作管理員以系統管理員身分執行、「AI 連線」開著、「先問我」關著時，左側 AI 狀態旁與設定頁會顯示一行提醒（只顯示，不跳視窗、不擋動作、不改設定）。
- 別的程式改設定檔時：收緊 AI 權限（關連線、打開「先問我」、不開放某一類）立刻生效；放寬要使用者在畫面上按「套用」。工作管理員沒開著時改的，啟動時照設定檔。
- AI 要求改東西的每一次（含拒絕、逾時、沒開放）記在 `ai-log.jsonl`：時間、工具、對象、結果、使用者有沒有確認、當時有沒有系統管理員權限；不記命令列，上限 1 MB。這份紀錄一般權限的程式改得到，用來回頭查看，不是防竄改的稽核紀錄。
- 「AI 連線」打開後，可以分別不開放「結束程式、改優先順序」「控制服務」「改啟動項目」「給 AI 看命令列與視窗標題」（預設都開放）。

## 比較敏感的 Windows API 與原因

匯入表以 release 版 `dumpbin /imports` 查得。表裡列的是本程式自己呼叫的；匯入表另外看得到 `SendInput`、`GetKeyboardState`、剪貼簿函式、`CredReadW`／`CredWriteW`／`CredDeleteW`（介面程式庫 GPUI 帶入；本程式不存取 Windows 認證管理員）、`DuplicateHandle`、`RegisterSuspendResumeNotification`、`GetLogicalDrives`，是視窗框架（GPUI）與 Rust 標準程式庫帶入的（「複製」功能經由框架使用剪貼簿）。

| API | 在哪個執行檔 | 原因 |
|---|---|---|
| `MiniDumpWriteDump` | 只在 `tm-dump.exe` | 「建立傾印檔案」功能（與內建工作管理員相同） |
| `ReadProcessMemory`、`WriteProcessMemory`、`CreateRemoteThread` | 四個都沒有匯入 | 打包腳本另外檢查 `tm.exe`、`tm-ai.exe` 不含這些名稱與 `MiniDumpWriteDump` |
| `OpenProcess`、`TerminateProcess` | `tm.exe`、`tm-admin.exe` | 查程式資訊、「結束工作」。另兩個執行檔的匯入表也有（Rust 標準程式庫帶入） |
| `SetPriorityClass`、`SetProcessAffinityMask`、`SetProcessInformation` | `tm.exe`、`tm-admin.exe` | 優先順序、親和性、效率模式。使用者勾了「在背景時一律使用效率模式」的程式，由 `tm.exe` 自動開關（只在工作管理員開著時；正常關閉時會嘗試還原自己開過的。權限不足的程式改不了，也可能還原不了） |
| `GetForegroundWindow`、`GetWindowThreadProcessId`、`EnumChildWindows`、`GetClassNameW` | `tm.exe` | 「在背景時一律使用效率模式」：清單上有程式時每 0.5 秒看一次哪個程式在前景。不掛鉤子 |
| `GetSystemPowerStatus` | `tm.exe` | 電池頁，以及「只在用電池時」的判斷 |
| `SetupDiGetClassDevsW`、`SetupDiEnumDeviceInterfaces`、`SetupDiGetDeviceInterfaceDetailW`、`CreateFileW`、`DeviceIoControl`（`IOCTL_BATTERY_QUERY_*`） | `tm.exe` | 電池頁：找電池裝置並查詢電量、容量、瓦數、循環次數。開啟裝置時要讀寫權限（查詢指令的要求），只送查詢指令；沒有電池的電腦找不到裝置就沒有這一頁 |
| 工作排程器 COM（`ITaskService`） | `tm.exe` | 「這是怎麼啟動的」：列出排程工作，比對哪一個執行這個檔案。只讀，不建立、不修改 |
| `OpenProcessToken`、`LookupPrivilegeValueW`、`AdjustTokenPrivileges`、`SetTokenInformation` | `tm.exe`、`tm-admin.exe`（`OpenProcessToken` 另有 `tm-ai.exe`） | 查程式是不是以系統管理員身分執行、確認管道另一端是誰；開 `SeDebugPrivilege`（小程式）、提高基本優先順序的權限（設即時時）、UAC 虛擬化開關 |
| `OpenSCManagerW`、`OpenServiceW`、`StartServiceW`、`ControlService` | `tm.exe`、`tm-admin.exe` | 服務清單與啟停。不建立、不改服務設定 |
| `RegCreateKeyExW`、`RegSetValueExW` | `tm.exe`、`tm-admin.exe` | 啟用／停用開機啟動項目（`Explorer\StartupApproved` 與市集應用程式的啟動狀態） |
| `ShellExecuteExW` | `tm.exe`、`tm-admin.exe` | 「執行新工作」、開啟檔案位置、提權啟動 |
| `WTSDisconnectSession`、`WTSLogoffSession`、`WTSSendMessageW`、`WTSConnectSessionW` | `tm.exe`、`tm-admin.exe` | 「使用者」頁的中斷連線、登出、傳訊息、連線 |
| `GetThreadWaitChain` | `tm.exe`、`tm-admin.exe` | 「分析等待鏈結」 |
| `RmStartSession`、`RmGetList` | `tm.exe` | 「誰占用檔案」 |
| `NtQuerySystemInformation`、`NtQueryInformationProcess`、`DeviceIoControl` | `tm.exe` 等 | 程式清單、效能數值、磁碟資訊 |
| `SruQueryStatsEx`、`SruFreeRecordSet`（`srumapi.dll`，執行時只從 System32 載入） | `tm.exe` | 「應用程式歷程記錄」的 CPU 時間：向 Windows 查目前使用者的使用紀錄，不提權、只讀 |
| `GetDiskFreeSpaceExW`、`GetDevicePowerState`、`DeviceIoControl`（儲存裝置查詢） | `tm.exe` | 磁碟剩餘空間與溫度；有人在看時才每 30 秒查一次，另外開了「磁碟剩不到」提醒時，沒人在看也會每 30 秒查一次剩餘空間（不查溫度）。先看硬碟是不是醒著，休眠的不查；傳統硬碟最近 30 秒內有讀寫才問溫度，不叫醒它。磁碟代號從效能計數器的實例名稱取得。不需要系統管理員 |
| `PdhOpenQueryW` 等效能計數器、`CallNtPowerInformation` | `tm.exe` | 使用率、CPU 功耗（Energy Meter 計數器）、效能上限、各核心時脈。不需要系統管理員、不裝驅動 |
| `PowerSettingRegisterNotification` | `tm.exe` | 知道螢幕關了沒有，螢幕關閉時暫停取樣 |
| `QueryInterruptTimePrecise`、`QueryUnbiasedInterruptTimePrecise` | `tm.exe` | 分辨跨日紀錄的空白是不是電腦睡眠 |
| `EvtQuery`、`EvtNext`、`EvtRender`（`wevtapi.dll`） | `tm.exe` | 一般帳號就能讀、只讀不寫。看 24 小時、7 天、30 天的圖時讀「系統」記錄的開機、關機、睡眠事件（最近 32 天），標出「電腦關機」；使用者查「這是怎麼啟動的」時讀「應用程式」記錄的當掉（1000）與沒有回應（1002），查服務紀錄時讀「系統」記錄裡服務控制管理員的事件（最近 30 天）。AI 工具查單一程式或服務時也會讀，結果交給 AI 工具 |
| `EvtQuery`、`EvtNext`、`EvtRender`、`EvtOpenPublisherMetadata`、`EvtFormatMessage`（`wevtapi.dll`）：事件時間軸 | `tm.exe` | 讀哪些見下面「事件時間軸讀哪些記錄」。只讀，取得事件原文 |
| `QueryDosDeviceW`（`Scsi0:`～`Scsi31:`） | `tm.exe` | 事件時間軸把控制器事件對到磁碟型號；有磁碟事件才查 |
| `CreateNamedPipeW`、`CreateMutexW` | `tm.exe` | 提權小程式與 AI 連線的管道；避免多個視窗重複記錄 |
| `RegisterHotKey`、`Shell_NotifyIconW` | `tm.exe` | 自訂的叫出視窗快捷鍵（預設不設）、系統匣圖示與通知 |
| `GetExtendedTcpTable`、`GetExtendedUdpTable` | `tm.exe` | 「連線」頁與 AI 工具查連接埠：列出本機的 TCP／UDP 連線與所屬程式。只讀 |
| `EnumWindows`、`InternalGetWindowText`、`ShowWindowAsync`、`SetForegroundWindow` | `tm.exe`、`tm-admin.exe` | 分出「應用程式」、讀視窗標題、「切換至」等視窗操作，以及把自己的視窗叫到前面 |
| `WinVerifyTrust`、`CertGetNameStringW`、`CryptCATAdminAcquireContext2`、`CryptCATAdminCalcHashFromFileHandle2`、`CryptCATAdminEnumCatalogFromHash`、`CryptCATCatalogInfoFromContext` | `tm.exe` | 驗程式的數位簽章（內嵌簽章，以及 Windows 系統檔用的型錄簽章）、取得發行者名稱；只用本機快取，不連網路 |
| `WTSEnumerateSessionsExW`、`WTSQuerySessionInformationW`、`WTSEnumerateProcessesExW` | `tm.exe`、`tm-admin.exe`（`WTSEnumerateSessionsExW` 只在 `tm.exe`，`WTSEnumerateProcessesExW` 只在 `tm-admin.exe`） | 「使用者」頁的登入工作階段與帳戶名稱；小程式查別的使用者的程式屬於哪個帳戶 |
| `CreateToolhelp32Snapshot`、`QueryFullProcessImageNameW`、`GetNamedPipeServerProcessId` | `tm-ai.exe`、`tm.exe`、`tm-admin.exe`（`GetNamedPipeServerProcessId` 只在 `tm-ai.exe`、`tm-admin.exe`） | AI 連線與提權小程式：找工作管理員有沒有開著、確認管道另一端是不是本程式；`tm.exe` 另用來找「背景效率模式」清單上正在跑的程式 |

## 事件時間軸讀哪些記錄

效能頁看 30 分鐘、24 小時、7 天、30 天的圖時在背景讀（開著時每分鐘一次），AI 工具呼叫 `events`、`overview`、`report` 時也讀。工作管理員開著時，啟動時與出現新的嚴重事件、程式當掉或沒有回應時也讀（提醒與存證用）；每份存證約 2 分鐘後補齊時再讀一次。只看最近 30 天。一般使用者權限；不讀「安全性」記錄；不清除、不寫入事件記錄；不連網；事件不另外存檔（出事自動存證除外；資安提醒另外記下它看到的變動名稱與時間，見下一節）。

| 記錄 | 提供者 | 事件編號 |
|---|---|---|
| System | `Microsoft-Windows-Kernel-Power`（嚴重事件） | 41 |
| System | `Microsoft-Windows-WER-SystemErrorReporting`（嚴重事件） | 1001 |
| System | `stornvme`、`storahci`（嚴重事件） | 129、11 |
| System | `disk`（嚴重事件） | 7、11、51、153、154 |
| System | `Display` | 4101 |
| System | `Microsoft-Windows-Resource-Exhaustion-Detector` | 2004 |
| System | `Service Control Manager` | 7031、7034 |
| Application | `Application Error`（程式當掉，也訂閱） | 1000 |
| Application | `Application Hang`（沒有回應，也訂閱） | 1002 |
| System | `Microsoft-Windows-WHEA-Logger`（1.3.0，嚴重事件） | 嚴重與錯誤層級 |
| System | `Microsoft-Windows-WindowsUpdateClient`（1.3.0） | 19、20 |
| System | `Microsoft-Windows-Kernel-Boot`（1.3.0） | 27 |
| System | `Microsoft-Windows-Kernel-General`（1.3.0） | 13 |
| System | `Microsoft-Windows-Kernel-Power`（1.3.0） | 109 |
| Application | `MsiInstaller`（1.3.0） | 1033、1034 |
| Microsoft-Windows-Partition/Diagnostic | （整個記錄） | 1006（只在有磁碟事件時，用來對磁碟型號；含磁碟型號與序號，序號只在本機比對） |

另外讀每個記錄最舊一筆的時間，用來說明紀錄只到哪一天。同一條時間軸也列 TM 自己的 `ai-log.jsonl`，以及檔案總管 FM 的（見上）。安裝與移除只列得出用 .msi（Windows Installer）裝的程式，其他方式裝的可能不會出現。

## 資安提醒讀什麼

預設開著（設定頁可整個關掉，寫在 `settings.json` 的 `security_off`）。只在工作管理員開著時做；一般使用者權限；只讀，不改任何系統設定、不擋、不結束程式；不連網、不掃描檔案內容、不裝驅動。

| 讀什麼 | 多久一次 |
|---|---|
| 已經在取樣的程式清單（名稱、位置、上層程式、簽章、是否提權、命令列） | 大約每 10 秒判斷一次 |
| 在對外介面接受連線的程式（TCP 接聽清單） | 每分鐘 |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU`（「執行」對話框紀錄） | 每分鐘 |
| 事件記錄 `Microsoft-Windows-Windows Defender/Operational`（1116 偵測、5007 排除項目變動）、`System`（104 記錄被清除），最近 30 天 | 每分鐘 |
| Windows 累積更新裝好的時間：`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\Packages` 底下名稱開頭 `Package_for_RollupFix` 或含 `hotpatch` 的子機碼（`CurrentState`、`InstallTimeHigh`、`InstallTimeLow`） | 每小時 |
| WebView2 版本與位置：`HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`（沒有再看 `HKCU\Software\Microsoft\EdgeUpdate\Clients\…`）的 `pv`、`location`，以及該版本資料夾的建立時間 | 每小時 |
| Windows 安全中心的防毒與防火牆狀態（`wscapi.dll`，只從 System32 載入）、SmartScreen、驅動程式封鎖清單、記憶體完整性（登錄機碼） | 每小時 |
| 開機啟動項目（`Run`、`RunOnce`、啟動資料夾）、服務（登錄機碼）、排程工作（工作排程器 COM，`\Microsoft\` 底下的只看動作指向使用者可寫位置的） | 每小時 |

寫下來的：`security.json`（見下「資料存在哪」），裡面是見過的啟動項目、服務、排程名稱與各自執行內容的指紋，認得的接聽程式路徑與遠端控制軟體名稱，略過清單（指令只存指紋），目前要看的項目（含程式路徑，可能有使用者名稱），與時間軸的變動。**不存命令列與指令內容**：「執行」紀錄與隱藏視窗的 PowerShell 只記程式名稱與指令的指紋。同一資料夾另有寫入時用的 `security.lock`；`security.json` 讀不懂時改名成 `security.broken-*.json` 留著。提醒會發 Windows 通知的只有：冒用系統程式名稱、「執行」紀錄、防護沒開、Defender 偵測。

## 子行程與管道

- 子行程：`tm-admin.exe`、`tm-dump.exe`；另外只有使用者操作時開啟的系統工具（資源監視器、服務管理畫面、檔案位置、瀏覽器、設定頁、系統登錄的偵錯工具）。`tm-admin.exe`（或以系統管理員身分開著的 `tm.exe`）在使用者按「誰讓電腦不能睡眠」時執行系統目錄的 `powercfg.exe /requests`，只讀。
- 具名管道（都拒絕遠端連線）：`\\.\pipe\tm-admin-<PID>-<亂數>`（提權小程式）、`\\.\pipe\TaskManagerTm.AI.<使用者 SID>`（AI 連線，開著時才有）。另外會當用戶端連 Docker 的 `\\.\pipe\docker_engine`（只在上面 1.5.0 說的情況）。

## 資料存在哪

| 位置 | 內容 |
|---|---|
| `%LOCALAPPDATA%\TaskManagerTm\settings.json` | 設定（壞掉時改名成 `settings.broken-*.json`）。含使用者釘住、不再提醒、在背景時一律使用效率模式的程式的完整路徑（路徑裡可能有使用者名稱） |
| `%LOCALAPPDATA%\TaskManagerTm\settings-new.json` | 1.1.1 起新增那幾項設定的另一份（畫面語言、系統匣長條、釘住清單、不再提醒清單、小視窗多顯示的內容、AI 的各個開關與「AI 要改東西時先問我」、背景效率模式清單與「只在用電池時」、資安提醒的開關），讓舊版視窗改寫 `settings.json` 之後還找得回來 |
| `%LOCALAPPDATA%\TaskManagerTm\history\` | 跨日紀錄：每分鐘整台總量與當時 CPU、記憶體、磁碟、網路、GPU 用最多的幾個程式名稱，保留 30 天、上限 64 MB |
| `%LOCALAPPDATA%\TaskManagerTm\history\alerts.jsonl` | 過去的提醒：時間與提醒文字（含程式名稱、PID、用量）。保留 30 天、最多 2000 則，不加密，工作管理員 TM 自己不上傳；AI 連線開著時 AI 工具查紀錄會一起拿到，也可能送到它的服務 |
| `%LOCALAPPDATA%\TaskManagerTm\ai-log.jsonl` | AI 動作紀錄（含程式名稱、PID、服務與啟動項目名稱）。最多 1 MB，滿了丟最舊的；設定頁可開啟、清除 |
| `%LOCALAPPDATA%\TaskManagerTm\incidents\` | 出事自動存證（內容與上限見上） |
| `%LOCALAPPDATA%\TaskManagerTm\serious.json` | 嚴重事件看到哪裡、哪一種什麼時候提醒過 |
| `%LOCALAPPDATA%\TaskManagerTm\cpu-history.json`、`history-since.txt` | 應用程式歷程記錄 |
| `%LOCALAPPDATA%\TaskManagerTm\security.json` | 資安提醒記住的東西（內容見「資安提醒讀什麼」），時間軸的變動最多 500 筆、30 天 |
| `%TEMP%\tm-whats-new.html` | 按「看更新內容」時寫的小網頁，只負責跳到手冊的那一段 |
| 只在記憶體 | 單一程式曲線（最近 30 分鐘），關掉程式就沒了 |
| 使用者自己選的位置 | 匯出的 CSV（預設「文件」）、傾印檔（含該程式的完整記憶體，可能有密碼等機密） |

移除程式後要清乾淨，刪除 `%LOCALAPPDATA%\TaskManagerTm\`。

## 沒有數位簽章

安裝檔與執行檔都沒有簽章，Windows 可能顯示「不明的發行者」或 SmartScreen 警告。請用下面的雜湊核對。

從 1.1.3 起，發佈頁上的安裝檔與免安裝版由 GitHub 的機器從公開原始碼編譯，附來源證明（build provenance attestation），可用 `gh attestation verify` 查；做法寫在專案的 README。它證明檔案從哪裡來，不是程式碼簽章。

## 核對雜湊

雜湊在發佈頁的 `SHA256SUMS.txt`。在下載的資料夾執行 `Get-FileHash <檔案> -Algorithm SHA256`，跟裡面同名的那一行比對；安裝檔是 `task-manager-tm-1.5.1-x64.msi`，免安裝版是 `task-manager-tm-1.5.1-x64-portable.zip`。

## 被防毒或 EDR 擋下時

本程式的行為（列舉行程、結束行程、讀寫啟動項目、提權小程式、記憶體傾印）容易被行為偵測標記。出版前用 Windows 內建的 Microsoft Defender 掃過，沒有報告問題；其他防毒或 EDR 的結果可能不同，主控台有沒有偵測紀錄要請 IT 查。需要放行時：下載的安裝檔與免安裝版用發佈頁 `SHA256SUMS.txt` 的雜湊；安裝後的程式檔另外用 `Get-FileHash` 取各自的雜湊，或用安裝路徑。
