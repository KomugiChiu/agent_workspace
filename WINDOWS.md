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
