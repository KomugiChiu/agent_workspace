# komugi agent workspace · Windows x64 ConPTY 測試版

這版左側保留 Project／Session 清單，右側改為 ConPTY 互動終端。使用 Windows 原生 Claude CLI，建議 Windows 10 22H2／Windows 11 x64。免安裝、未簽章，無需額外安裝 Rust、MinGW 或 Wine。套件沒有內附 Claude CLI 或憑證。

## 開始使用

先在平常使用的 Windows PowerShell 確認 CLI 可用與驗證狀態。

```powershell
claude --version
claude auth status
```

若需要帳號登入，使用原本 CLI 的登入方式。從解壓縮目錄執行。

```powershell
.\komugi-agent-workspace.exe --dark --project "C:\work\my project"
```

也可直接雙擊 EXE，再按「開啟專案…」。只有實際開啟的對話才啟動 CLI。點既有對話會以對應專案的 cwd 執行互動式 `claude --resume <session-id>`；新對話用 `--session-id <new-uuid>`。CLI 可能顯示首次設定、信任目錄或登入提示，直接在終端內操作。從未送出訊息的空白對話可能尚未產生 Claude 的 JSONL 紀錄。

## 分頁與關閉

- 點左側對話或右側分頁切換。已開啟的 Session 繼續使用原程序，背景任務和輸出持續處理。分頁列可水平捲動，左側仍能切換到全部對話。
- 分頁「×」會停止該 CLI 程序及其工具子程序，保留已由 CLI 儲存的對話。正在執行的任務也會被停止，已完成的檔案修改不會復原。
- 按「重新開啟」或再點同一個對話即可 Resume。若 CLI 自行退出，會保留最後畫面及退出狀態，關閉並重新開啟可繼續。
- 關閉整個 App 會停止所有由 App 管理的終端程序。外部 PowerShell／Windows Terminal 的程序不受影響。
- 請避免從兩處同時向同一個 session 傳送訊息。外部 Terminal 的既有對話仍可掃描到，但此版不會接管外部正在執行的程序或鏡像該終端的即時畫面。
- 對話列右鍵可隱藏或還原，側欄空白處右鍵可切換是否顯示隱藏紀錄。

## 鍵盤與文字

直接點右側終端輸入。Enter、方向鍵、Tab、Escape、Ctrl+C 等交給 CLI 處理。Shift+Enter 以 Escape+Enter 傳入。模型、effort、權限和用量由 Claude 自己的 `/model`、`/effort`、`/permissions`、`/usage` 介面操作。App 不替 CLI 自動選擇或批准。

Ctrl+V 貼上，若 CLI 開啟 bracketed paste 則使用該協定。中文輸入使用 Slint 的文字輸入元件接收提交文字，原生 Windows IME 仍待實機測試。拖曳側欄或調整視窗會變更終端行列數。

滑鼠滾輪或 Shift+PageUp／PageDown 回看，保留最多 2,000 行終端捲動紀錄，這不會截短 Claude 的對話檔。「回到最新」返回輸入畫面。「選取／複製」或 Ctrl+Shift+C 開啟目前畫面文字快照，可以拖曳選取並 Ctrl+C，之後按「返回輸入」。選取快照期間 CLI 繼續在背景執行。

目前提供基本 VT／ANSI 顏色、游標、清屏、替代畫面及中文寬字元，不是完整 Windows Terminal。CLI 選單建議用鍵盤操作，尚未實作應用程式滑鼠回報、圖片協定或完整功能鍵編碼。終端本身固定使用深色底，App 側欄可以切換深淺色。

## CLI 與資料位置

沿用目前使用者的 CLI 環境、模型、權限及專案設定。預設 Session 位置為 `%USERPROFILE%\.claude\projects`，若已設定 `CLAUDE_CONFIG_DIR`，則讀取該資料夾的 projects。本版未整合 WSL CLI。

依序尋找 .local\bin、PATH 和常見 npm 安裝位置。若有多個版本，可在同一個 PowerShell 指定原生 EXE 的絕對路徑。

```powershell
$env:KOMUGI_CLAUDE_EXE = "C:\tools\claude.exe"
.\komugi-agent-workspace.exe --project "C:\work\my project"
```

App 的 projects.json、hidden.json 和獨立對話工作目錄 chats 位於 `%LOCALAPPDATA%\komugi-agent-workspace`。若依賴 Shell 環境變數，從同一個 PowerShell 啟動。

## 驗證範圍與測試順序

Windows EXE 已由 Ubuntu 交叉編譯，PE32+ x64、GUI 子系統、DLL 匯入表和 ZIP／SHA256 已檢查。Linux 真實 PTY 已驗證兩個 CLI 程序、背景輸出、切換不重啟、Resize、關閉保留 JSONL、以同一 ID Resume，以及退出 App 清理子程序。另用官方 Claude CLI 2.1.346 搭配隔離本機模型端點驗證互動式續聊與原生 /usage 畫面。

若 ConPTY 在實機上出現問題，可以加上 `--chat-ui` 暫時使用先前的結構化聊天介面，保留相同 Session 紀錄。

本次 Wine 9 能建立 ConPTY 和子程序，但測試子程序立即讀到輸入結束，未能驗證 Windows 互動輸入輸出。這不等同於原生 Windows 測試通過。建議實機依序測試一個 Session 的 /usage、中文輸入、第二個 Session 背景執行、切回第一個、關閉第二個、重新開啟和視窗縮放。

每個已開啟的 CLI 都會常駐並占用自己的記憶體。關閉不使用的終端可降低用量。之前 SDK 模式的記憶體數據不適用於這個版本。

```powershell
Get-FileHash .\komugi-agent-workspace.exe -Algorithm SHA256
```

可將結果與 SHA256SUMS.txt 比對。ZIP／EXE 保留在本機，不納入 Git。


## SSH 遠端 Linux

左側按「SSH…」，Host 可輸入 `ssh oaalnx40`、`oaalnx40` 或 `user@hostname`，再瀏覽或輸入 Linux Project 的完整路徑，按「開啟 Project」。點選既有 Session 即在遠端執行 `claude --resume <id>`。新對話也儲存在遠端，由遠端 Claude CLI 沿用自己的設定、登入與權限。

使用 Windows OpenSSH Client，沿用 `%USERPROFILE%\.ssh\config`、金鑰和 ssh-agent。連接埠、ProxyJump 等參數請寫在 SSH config；Host 欄位接受主機別名，不解析任意命令列參數。先在 Windows Terminal 執行一次 `ssh oaalnx40`，確認主機金鑰並能透過金鑰或 agent 登入。清單查詢採 BatchMode，不會彈出密碼提示；僅有密碼登入的主機目前不支援清單查詢。

Linux 需安裝 Python 3 與 Claude CLI。App 透過 SSH 讀取遠端資料夾和 Session 中的標題等資訊，不下載整份對話。遠端連線與 Project 路徑存於 App 的 remote-projects.json；不儲存密碼或私鑰。連線查詢在背景執行，最多等待 25 秒；目前作用中的遠端 Project 每 10 秒更新 Session 清單。其他終端內開啟的新對話會出現在清單，終端分頁本身顯示各自程序的輸出。

關閉遠端分頁會中斷該 SSH 連線並保留 Linux 對話檔。遠端工具子程序是否結束取決於 SSH／Shell 的終止行為。重新開啟會先查詢 Session，再使用同一 ID resume。

已用真實 OpenSSH Client 與隔離本機 SSH 伺服器驗證別名、金鑰、資料夾瀏覽、含中文／空白／單引號的路徑、既有對話 resume、互動輸入及關閉再開啟；遠端 Claude 由互動 PTY fixture 模擬。尚未在原生 Windows 或使用者實際 Linux 主機驗證此連線流程。

## 外觀與輸入

新圖示為麥穗。左上齒輪可設定介面字型／大小、終端字型／大小與中文輸入列，立即套用並儲存在 settings.json。字型須已安裝，終端建議等寬字型。

終端修正組字時的按鍵轉送與預編輯文字顯示；底部多行輸入列可先完成中文組字，再「貼入終端」或「送出」，Enter 在輸入列中換行。原生 Windows 11 IME 仍需實機驗證。

Ubuntu 已以實際 Fcitx5 拼音驗證多行輸入列與直接終端的「你好」組字／提交，並檢查組字按鍵沒有提早送入 PTY。X11 修正使用固定版本 winit 的局部修補，保留 context 重建時的焦點；不改動 Windows 平台程式碼。修補來源與範圍見 vendor/winit/KOMUGI_PATCH.md。

Windows 的「開啟 CMD」會在 ConPTY 分頁執行系統 cmd.exe；嵌入畫面仍由 App 繪製。遠端 Project 同一按鈕改為「遠端 Shell」。

外觀設定也會在正常關閉 App 時儲存當前深淺色模式、側欄寬度與中文輸入列開關。每個 Session 的多行草稿各自保留，切換再返回會還原；未送出的草稿目前不跨 App 重啟保存。

## 從映射磁碟讀取 Linux Session

Windows 若可讀取 Linux 的 `.claude/projects`，可在齒輪設定按「Session 來源…」：

1. 輸入來源資料夾，例如 `I:\claude\projects`，或按「瀏覽…」選擇 projects 這一層。
2. 輸入這份紀錄所屬 Linux 的 SSH Host，例如 `ssh oaalnx40`。
3. 按「儲存並讀取」，關閉設定後，左側會依紀錄內的 Linux cwd 自動列出 Project 與 Session。
4. 點選對話，即透過 SSH 在該 Linux 工作目錄執行原版 Claude resume。新對話也在 Linux 執行。

不必把 Linux Project 掛載到 Windows，也不必逐一設定 Project 路徑映射。選擇的是 Linux 的 Session 紀錄根目錄；不能將同一份來源綁定到沒有這些紀錄的另一台主機。CLI 的工作目錄、登入、權限及設定繼續使用 Linux 環境。來源應對應遠端 Claude 正在使用的 config，Windows 的 Claude 設定不會被替換。

此模式的清單查詢只讀映射目錄，不透過 SSH 取得 metadata，因此不需要 Linux Python 3，也不必連線即可列出對話。續聊仍需要可用的 SSH 連線和遠端 Claude CLI；不會改由 Windows Claude 繼續 Linux 對話。右側仍是互動終端，並非離線全文檢視器。

來源設定存於 App 的 session-sources.json，可新增、編輯、移除。正常啟動後自動讀取，每 10 秒在背景重整；也可手動重整。未變更的 JSONL 使用 metadata 快取，唯讀掃描，不複製或修改來源。來源不可用時保留既有清單並顯示錯誤；移除來源會改回一般 SSH Project，保留終端與對話檔。

已在 Ubuntu 用隔離共享目錄與真實 OpenSSH Client 驗證：清單查詢沒有 SSH metadata 呼叫、掃描不變更 JSONL、Linux cwd 歸類、同 ID resume、關閉重開與 App 重啟載入。Windows 映射磁碟和原生 ConPTY 仍需實機確認。

## 回應完成與權限通知

開啟「齒輪 → 通知…」可設定「回應完成」、「等待權限確認」及「只在 App 不在前景時通知」，三項預設開啟。按「測試通知」可在前景直接驗證系統通知管道；儲存後沿用至下次啟動。

支援 App 啟動的本機 Claude 終端、SSH 終端，以及由掛載 Session 來源 resume 的終端。App 在前景時預設不提醒，即使事件來自另一個分頁。關閉「只在 App 不在前景時通知」可改為所有事件都提醒。事件開關會立即過濾通知；若開啟終端時兩種通知都關閉，之後重新開啟通知需關閉並重開該終端，才會掛上 hooks。

終端透過 Claude 的 Stop 與 Notification(permission_prompt) hooks 取得事件，使用 terminalSequence 經 PTY 傳回 App；SSH 不需要開額外網路埠或在 Linux 安裝通知服務。透過 --settings 只為該程序加入通知 hooks，保留檔案設定及其他 hooks；不會把 App hooks 寫入使用者或 Project 的設定檔，也不會替你批准權限。CLI 若被設定為 disableAllHooks，通知 hooks 也會被停用。

使用官方 Claude CLI 2.1.346 實測。需要支援 terminalSequence 與命令 hooks 的版本；過舊版本可能沒有事件通知。「等待權限確認」沿用 Claude permission_prompt 的時機：終端權限提示出現後，未繼續輸入約六秒才發送；已自行批准、拒絕或 auto mode 直接允許的操作，不會觸發等待通知。詳細語意見 [Claude hooks 文件](https://code.claude.com/docs/en/hooks#notification)。

Windows 透過原生 Shell 通知顯示橫幅，使用 App 圖示，沒有常駐 PowerShell 程序。Windows 11 的這類橫幅是暫時提示，不會在消失後保留於通知中心；系統勿擾或通知設定可能隱藏它。詳見 [Microsoft Shell_NotifyIcon 文件](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw)。目前沒有點擊通知切換 Session 的功能。Ubuntu 使用 notify-send，需要桌面通知服務。

只讀取檔案清單、由其他 Terminal 獨立啟動的 CLI，不會自動取得 App 專用 hook 的事件。原本 --chat-ui 模式則直接使用 SDK 的完成與權限事件。通知只顯示 Project／Session 名稱，不帶回應全文。

已測試前景抑制、背景完成／權限提醒、手動測試通知、設定保存、官方 CLI 的真實 Stop／權限提示、原有 hooks 保留，以及透過真實 SSH PTY 傳遞事件。測試以隔離通知接收器取代桌面通知服務；Windows 原生橫幅仍需實機驗證。
