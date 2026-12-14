# komugi agent workspace · Windows x64 測試版

目標為 Windows 10/11 x64。這是未簽章的可攜式測試程式。解壓縮後執行 komugi-agent-workspace.exe。套件沒有內附 Claude CLI、登入憑證或模型。正常使用不需要安裝 Rust、MinGW 或 Wine。

## 快速測試

1. 在 Windows 原生 PowerShell 檢查 Claude CLI。請使用與平時相同的 Windows 帳戶及環境。

```powershell
claude --version
claude auth status
```

如需 Claude 帳號登入，可執行 `claude auth login`。若使用其他驗證方式，沿用原本可在 Terminal 工作的設定。

2. 在解壓縮目錄開啟 PowerShell。將範例路徑換成已信任、曾在 Windows Claude CLI 使用的專案。

```powershell
.\komugi-agent-workspace.exe --dark --project "C:\work\my project"
```

也可直接雙擊 EXE，在左側選「開啟專案…」。只測 GUI 可使用 `--demo`。

3. 檢查標題列的工作目錄與側欄歷史，選擇測試用對話並傳送訊息。App 使用原本的 session ID 續聊。請勿從兩處同時傳送至同一個 session。實際請求可能產生用量。
4. 等回覆完成後，在另一個 PowerShell 以相同工作目錄執行 `claude --resume`。選擇同一對話，確認 GUI 在 CLI 寫入紀錄後自動更新。
5. 在專用測試目錄，從 GUI 請 Claude 寫入新的測試檔，檢查收到的工具參數。可先拒絕，再請求一次並選「僅允許這次」。已被原設定允許或禁止的工具可能不會詢問。獨立 Terminal 啟動的任務仍由原 Terminal 確認。

## 找不到 CLI 或 Session

- 本版呼叫 Windows 原生 CLI，未整合 WSL 的 Linux CLI 或 Linux 對話目錄。預設讀取 `%USERPROFILE%\.claude\projects`，若已有 `CLAUDE_CONFIG_DIR`，則讀取該目錄下的 projects。請選擇建立對話時的實際工作目錄。
- 程式會尋找使用者的 .local\bin、PATH、常見 npm 全域安裝位置。若有多個版本或自訂路徑，可在同一 PowerShell 明確指定原生 EXE，請換成實際位置。

```powershell
Get-Command claude -All
$env:KOMUGI_CLAUDE_EXE = "C:\tools\claude.exe"
.\komugi-agent-workspace.exe --project "C:\work\my project"
```

- `KOMUGI_CLAUDE_EXE` 必須是 EXE 的絕對路徑，不能指定 .cmd 或 .ps1。如果依賴 Shell 環境變數，請從同一 PowerShell 啟動 App。
- GUI 自己的專案清單放在 `%LOCALAPPDATA%\komugi-agent-workspace\projects.json`，獨立聊天的工作目錄是同層的 chats。設定與對話仍由 Claude CLI 管理。
- 可用 `Get-FileHash .\komugi-agent-workspace.exe -Algorithm SHA256` 比對 SHA256SUMS.txt。

## 驗證範圍

由 Ubuntu 交叉編譯，已在隔離 Wine 9 環境以官方 Windows Claude Code 2.1.346 和本機測試模型端點驗證啟動、中文路徑、載入歷史、續聊、設定繼承、Terminal 同步、拒絕與單次授權。Wine 的原生選擇器視窗顯示黑色，建議先用 --project。尚未在原生 Windows 或 Anthropic 雲端實測。
