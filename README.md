# komugi agent workspace ︱ Claude Code 桌面介面

Ubuntu 24.04 x86_64。Rust + Slint 1.19.1、winit X11、Software Renderer。使用者自行安裝及登入原版 Claude Code，GUI 不管理金鑰。測試版本為 2.1.346。

[權限視窗 100 次測試與優化結果](dialog-memory.md)

為相容既有使用者，資料目錄仍沿用 nvt-agents。

## Windows ConPTY 終端版本

Windows 預設使用左側 Project／Session 清單和右側互動終端。點選既有對話會 Resume，已開啟的終端可在分頁間切換，關閉分頁保留 Claude 對話紀錄。`/usage` 等指令由原版 CLI 處理。詳見 [Windows 操作與驗證範圍](WINDOWS.md)。

![Ubuntu PTY 下的官方 Claude CLI /usage 畫面](preview-terminal.png)

[終端傳輸與 VT 畫面解析](src/terminal.rs) 使用 portable-pty（Windows ConPTY）及 vt100，畫面由 Slint Software Renderer 繪製。Windows Job Object 會在關閉終端時清理 CLI 及工具子程序。Ubuntu 可加上 `--terminal` 使用 Unix PTY，離線 demo 和原本 Ubuntu 聊天模式仍可執行。

```sh
cargo test --release --locked -- --test-threads=1
python3 tests/terminal_ui.py
python3 tests/terminal_claude.py
```

前者以隔離 CLI fixture 驗證實際 PTY、並行與關閉恢復；後者用官方 CLI 和隔離本機模型端點驗證互動式續聊。兩者都需要 Xephyr、xauth、xwininfo、xwd、ffmpeg 及 libXtst。尚未在原生 Windows 完成互動實測，Wine 限制見 Windows 指南。下方 SDK 聊天模式與記憶體資料保留作歷史參考。

## SSH、外觀設定與中文輸入

左側「SSH…」可直接輸入 `ssh oaalnx40`，選擇 Linux Project，讀取並 resume 遠端 Session。沿用 Windows OpenSSH config、金鑰和 agent，遠端沿用 Linux 的 Claude 設定。遠端需要 Python 3；清單查詢目前需非互動金鑰登入。詳見 [SSH 操作說明](WINDOWS.md#ssh-遠端-linux)。

齒輪提供字型與大小設定；正常退出會保留深淺色、側欄寬度與輸入列開關。各 Session 的多行草稿獨立保留於執行期間。底部輸入列與直接終端已用真實 Fcitx5 中文組字驗證，Windows 原生 IME 仍需實機驗證。

X11 的輸入 context 重建焦點修補固定於 [winit 本機副本](vendor/winit/KOMUGI_PATCH.md)，不增加執行時依賴。中文輸入測試需 Fcitx5、拼音引擎及私人 D-Bus：

```sh
dbus-run-session -- python3 tests/terminal_ime.py
```

Windows 能讀取 Linux 的 projects 映射目錄時，可在「設定 → Session 來源…」填入例如 `I:\claude\projects` 與 `ssh oaalnx40`。App 由 JSONL 的 Linux cwd 自動歸類 Project，不需 SSH metadata 查詢；點選後仍在 Linux resume。[詳細操作](WINDOWS.md#從映射磁碟讀取-linux-session)。

SSH 整合測試使用隔離的 localhost SSH 伺服器與真實 OpenSSH Client，CLI 以 PTY fixture 模擬，不使用真實帳號或 API。測試額外需安裝 Python `asyncssh`：

```sh
python3 tests/ssh_workspace.py
KOMUGI_TEST_MOUNTED=1 python3 tests/ssh_workspace.py
```

## 通知

「設定 → 通知…」提供回應完成、等待權限確認與只在背景通知，預設皆開啟。支援本機、SSH 及掛載來源 resume 的 App 終端；採 CLI hooks 的正式事件，不靠畫面文字辨識。Windows 使用原生通知橫幅，Ubuntu 使用 notify-send。[操作與驗證範圍](WINDOWS.md#回應完成與權限通知)。

通知測試使用隔離的本機接收器，不觸發使用者桌面提示：

```sh
KOMUGI_TEST_NOTIFICATIONS=1 python3 tests/terminal_ui.py
KOMUGI_TEST_NOTIFICATIONS=1 python3 tests/terminal_claude.py
KOMUGI_TEST_NOTIFICATIONS=1 python3 tests/ssh_workspace.py
```

## Windows x64

[Windows 測試指南](WINDOWS.md)。建置後的可攜式 ZIP 位於 `dist/komugi-agent-workspace-windows-x64.zip`。

從 Ubuntu 重建需 Rust 工具鏈、MinGW-w64 x86_64、file、binutils、zip 與 unzip。若使用本次 /tmp 的暫存編譯器，先執行文件下方的 Rust 環境設定，並將 /tmp/komugi-mingw/usr/bin 加入 PATH。

```sh
rustup target add x86_64-pc-windows-gnu
./scripts/build-windows-x64.sh
```

Windows 使用原生選擇器、Windows 檔案監聽及無主控台的 CLI 子程序。設定和資料位置見測試指南。下列指令與記憶體數據適用於 Ubuntu。

## Ubuntu 執行

```sh
claude auth status
# 尚未登入且需要使用 Claude 帳號時
claude auth login
# 在本專案根目錄啟動
./target/release/komugi-agent-workspace
# 或直接指定已信任的專案
./target/release/komugi-agent-workspace --dark --project "/path/to/project"
```

- 按「開啟專案…」選擇信任的資料夾（使用 Zenity），選取側欄既有對話即可讀取歷史，送出才會啟動 CLI。標題列顯示實際工作目錄。同一資料夾可使用右上「專案內對話」新增 session。
- 「新對話」使用獨立目錄 `$XDG_DATA_HOME/nvt-agents/chats`，未設定 XDG_DATA_HOME 時使用 `~/.local/share/nvt-agents/chats`。這是工作目錄，不提供沙箱隔離。App 將選過的專案路徑存在同層的 projects.json，草稿只存於記憶體。
- CLI 與 GUI 共用 `$CLAUDE_CONFIG_DIR/projects` 或 `~/.claude/projects`。GUI 只讀 JSONL，顯示使用者、助手文字與工具名稱，不呈現完整工具內容、內部思考或重建分支。歷史依檔案順序呈現，實際續聊上下文由 CLI 決定。左下角顯示同步狀態，可按「重整」手動重新載入。
- 每次送出以專案為 cwd，透過 stdin 傳入文字，執行 `claude -p --verbose --output-format stream-json --include-partial-messages --input-format stream-json --permission-prompt-tool stdio`，舊對話加 `--resume <UUID>`。沿用 CLI 的環境、設定、權限和 hooks，未覆寫模型或提供略過權限的旗標。若依賴 shell 環境變數，從同一個 Terminal 啟動 GUI。工具授權由 GUI 收取確認請求。一次只允許一個請求，橘色方塊停止目前 CLI，已執行的操作不會復原。
- 需 X11 或 XWayland，字型建議 Noto Sans CJK TC 與 Noto Sans Mono CJK TC。Windows 原生環境待驗證。

![實際 GUI 續聊，本機測試端點](preview-cli.png)

## 即時同步與權限確認

- 左下角綠點表示檔案監聽已啟動。在同一個使用者和同一個 Claude 設定目錄下，從 Terminal 啟動或續聊。展開專案可以看到新增的 session，開啟相同的對話可以看到後續紀錄。正在看別的對話或有未送出的草稿時，新增的 session 不會搶走焦點。若是該專案的空白對話且沒有草稿，會自動切換到新紀錄。
- Linux 透過 notify / inotify 監聽目錄變更，合併約 110 ms 內的事件。增量解析當前 JSONL，等待寫完的半行，檔案縮短或替換時重新讀取。畫面更新受 CLI 寫入時間影響，無法顯示尚未落盤的 Terminal token。CLI 關閉儲存或檔案系統不支援通知時，可能無法自動更新。避免同時從兩處對同一個 session 發送請求。
- 由 GUI 啟動的任務會將 CLI 的 can_use_tool 請求帶到視窗。核對工具、工作目錄與可捲動的 JSON 參數後，按「僅允許這次」或「拒絕」，也可停止任務。送出的決定只對應目前請求 ID，沒有永久放行選項。停止不能撤回已執行的操作。已由 CLI 設定允許或禁止的操作可能不會詢問。獨立啟動的 Terminal 仍在原處授權。
- 測試使用真實 Claude CLI 2.1.346、隔離的專案與設定，以及僅綁定本機的測試模型端點。沒有使用雲端推論、實際使用者憑證或既有對話。外部 CLI 測試以獨立的 claude -p --resume 程序寫入同一對話，另建立新對話確認側欄自動更新。GUI 寫入測試先拒絕，確認檔案不存在，再單次允許，驗證暫存檔內容和工具回傳結果。

![GUI 權限確認](preview-permission.png)

[Terminal 寫入後的 GUI，保留草稿](preview-sync.png)

### v4 Ubuntu 記憶體量測（字型優化前）

```sh
python3 tests/measure_cli.py 3
KOMUGI_LIVE_TEST=1 python3 tests/measure_cli.py 3
```

兩組各三輪，依序執行。以 1120 × 760 內容區在 Xephyr 實測。依 PID 讀取 /proc 的 smaps_rollup，約每 100 ms 取樣。每輪取樣中位數再取三輪中位數，回覆結束後每輪取一次。PSS 分攤共享頁，RSS 計入整頁，單位均為 MiB。未計入測試伺服器、Xephyr 或工具子程序。測試端點串流延遲約三秒，權限等待期每輪取八筆。這些是短對話實測，不能代表大型專案、長時間運行或真實 MCP 工作量。

| 階段 | GUI RSS | GUI PSS | CLI RSS | CLI PSS |
|---|---:|---:|---:|---:|
| 載入對話後待機 | 30.15 | 17.79 | 0.00 | 0.00 |
| 外部 CLI 續聊 | 30.66 | 18.28 | 128.27 | 125.77 |
| GUI 送出一般訊息 | 30.66 | 18.03 | 128.27 | 125.86 |
| 一般回覆完成 | 30.70 | 18.07 | 0.00 | 0.00 |
| 首次權限等待 | 37.86 | 23.23 | 132.72 | 130.27 |
| 再次權限等待 | 37.97 | 23.29 | 132.81 | 130.34 |
| 授權操作結束 | 38.02 | 23.34 | 0.00 | 0.00 |

[外部監聽與權限測試](memory-live.csv) · [一般串流測試](memory-stream.csv)

## v3 CLI 整合測試與量測（歷史資料）

```sh
python3 tests/measure_cli.py 3
# 加測 Zenity 選擇器
KOMUGI_PICK_TEST=1 python3 tests/measure_cli.py 1
```

測試使用 Xephyr、xauth、xwininfo、xwd、ffmpeg、libXtst 及 Python 3。每輪建立暫存 HOME、Claude 設定與專案，僅以測試金鑰連線本機 127.0.0.1 的 Messages API 替身。先用真實 CLI 建立紀錄，再啟動 GUI 選取該專案並傳送第二輪。測試檢查設定的模型、第一輪問答是否隨續聊送到本機端點、原 JSONL 是否有新答案，以及 CLI 是否已退出。示範文字 seed-answer 與 resume-ok 是測試端點回覆。沒有使用 Anthropic 雲端模型，無法推估實際大型專案、外掛或 MCP 的總用量。

三次獨立啟動。以 /proc 的 smaps_rollup 約每 100 ms 取樣，先計算每輪中位數再取三輪中位數。CLI 串流欄位從本機端點收到續聊到程序退出，包含刻意延遲的三秒串流及收尾。峰值欄取三輪觀測到的最大 VmHWM。GUI 與 Claude 各計自己的 PID，不含 Xephyr、本機測試端點、MCP 或其他子程序。各輪原始統計見 [memory-cli.csv](memory-cli.csv)。

| 階段 | RSS MiB | PSS MiB | 私有 MiB | 峰值 RSS MiB |
|---|---:|---:|---:|---:|
| GUI 已載入歷史 | 29.47 | 17.27 | 14.54 | 29.56 |
| GUI 續聊中 | 30.05 | 17.51 | 14.73 | 30.13 |
| CLI 全程 | 128.20 | 125.72 | 125.49 | 133.98 |
| CLI 串流與收尾 | 128.50 | 126.05 | 125.83 | 133.98 |
| GUI 回覆後 | 30.10 | 17.55 | 14.78 | 30.17 |

## 離線 UI 示範與先前基準

只有以下模式使用模擬對話，不會執行 Claude。

```sh
./target/release/komugi-agent-workspace --demo
./target/release/komugi-agent-workspace --empty
./target/release/komugi-agent-workspace --long
```

### 操作

- 左下角切換深淺色，或啟動時加上 `--dark`。拖曳側欄右邊界調整寬度，雙擊還原至 253 px。主題與欄寬只套用於當次執行。
- Shift + Enter 換行，Enter 送出。輸入區會隨行數增高，超出上限時捲動。
- 在單一文字或程式碼區塊內拖曳選取並按 Ctrl+C。點「複製程式碼」可複製整段內容，略去圍欄及結尾換行。
- 訊息顯示時解析 Markdown，支援標題、粗斜體、清單、行內程式碼及多個程式碼區塊。未提供語法上色、表格排版或遠端圖片載入。未支援的標記可能保留原文。
- 測試 Markdown 時，可將下列內容貼入對話並送出，查看自己的訊息。

~~~~
## 範例

**重點** 與 `inline`

1. 第一項
2. 第二項

```rust
fn main() {
    println!("Hello");
}
```
~~~~

## 重建與量測

使用本次安裝的暫存工具鏈時先執行以下兩行。若已有 Rust stable，可略過。暫存工具鏈可能在系統重啟後清除。

```sh
export CARGO_HOME=/tmp/nvt-cargo RUSTUP_HOME=/tmp/nvt-rustup
export PATH="$CARGO_HOME/bin:$PATH"
```

在有圖形顯示的桌面執行以下指令。量測前請先關閉其他原型視窗。

```sh
cargo build --release --locked
cargo test --release --locked -- --test-threads=1
python3 measure.py
```

## v2 離線原型記憶體實測（歷史資料）

Ubuntu 24.04.4 x86_64，Rust 1.100.1，Release，1120 × 760 內容區，縮放 1 倍。每輪依序啟動三個獨立程序，每次啟動 3 秒後，間隔 150 ms 取樣 10 次。每輪取中位數，再取三輪的中位數。資料來自 /proc/PID/smaps_rollup。只計應用程式本身，排除桌面合成器與量測工具。原始各輪結果見 [memory.csv](memory.csv)，峰值欄取自 /proc/PID/status 的 VmHWM。

空白對話仍保留示範專案與預設對話資料。一般對話有四則訊息，含 Bash 範例。長對話在記憶體建立 5,000 則帶編號的短訊息，用 ListView 顯示，測試時自動跳至開頭、中間數處與最後一則。兩種對話的字形和排版不同，無法直接用差值推算每則訊息成本。

本次使用預設淺色模式，對照 [第一版資料](memory-v1.csv)。單位為 MiB。

| 情境 | RSS | PSS | 私有 | 匿名 PSS | 第一版 PSS | PSS 變化 |
|---|---:|---:|---:|---:|---:|---:|
| 空白 | 29.89 | 16.99 | 14.14 | 2.96 | 16.05 | +0.94 |
| 一般 | 33.18 | 18.03 | 14.63 | 3.17 | 17.11 | +0.92 |
| 5,000 則 | 32.75 | 18.48 | 15.32 | 3.92 | 17.38 | +1.10 |

RSS 計入全部駐留的共享頁，PSS 按共享比例分攤，私有欄為 Private_Clean 加 Private_Dirty。數值受字型、共享程式庫與視窗大小影響。結果僅代表 GUI 的短時間取樣，未包含真實 CLI、長篇工具輸出或 Windows 開銷。


## 模型、權限與隱藏對話

對話上方選單可選 CLI 預設模型或 sonnet / opus / haiku，以及 CLI 預設 effort 或 low / medium / high / xhigh / max。選擇從下一次傳送開始生效，本次 App 關閉後恢復 CLI 設定。模型及 effort 是否支援由安裝的 CLI 和帳號決定。

權限選單可沿用 CLI、手動確認、自動編輯、Claude Auto 或 Plan。自動編輯使用 acceptEdits，Claude Auto 使用 CLI 的 auto 模式。Auto 的帳號、模型限制及錯誤由 CLI 回傳，不會由 GUI 自行略過權限。相關語意見 [Claude Code 權限文件](https://code.claude.com/docs/en/permissions)。

「隱藏／還原」作用於目前已保存的對話，「包含隱藏」可找回被隱藏的紀錄後再還原。這版提供可還原的隱藏功能，原始 JSONL 保留。隱藏名單存於 App 資料目錄的 hidden.json。

修正 App 重啟載入 Project 時未掃描 Sessions 的問題，並以 JSONL 內的 cwd 確認專案，避免 CLI 編碼目錄變動導致找不到紀錄。尚未送出的空白對話與草稿仍只保留在記憶體。
