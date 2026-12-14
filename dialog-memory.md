# komugi agent workspace 權限視窗記憶體測試

在 Ubuntu 24.04 x86_64 使用 Slint 1.19.1 Software Renderer，Xephyr 1120 × 760，縮放 1 倍。每組使用全新 Release 程序，組內不重啟 GUI。控制協定測試替身傳送相同的 Write 參數（含中文路徑）及不同 ID，交替按拒絕和單次允許，各 50 次。檢查視窗畫素、100 個請求 ID 和決策，沒有執行實際工具。每次開啟及關閉後等待 35 ms 再讀 /proc/PID/smaps_rollup 和 smaps。最後一筆 settled 在測試替身結束後 3 秒取得，包含程序結束處理與結果訊息。

| GUI PSS（MiB） | 啟動 | 第 1 次關閉 | 第 50 次 | 第 75 次 | 第 100 次 | 3 秒後 |
|---|---:|---:|---:|---:|---:|---:|
| [原版](dialog-before.csv) | 17.65 | 22.92 | 22.95 | 22.96 | 22.96 | 22.96 |
| [等寬 CJK](dialog-after.csv) | 17.66 | 18.76 | 18.76 | 18.76 | 18.77 | 18.80 |
| [共用 UI 字型，正式版](dialog-shared.csv) | 17.80 | 18.35 | 18.39 | 18.40 | 18.40 | 18.43 |

原版第 100 次關閉比啟動多 5,434 KiB，其中 4,794 KiB 是檔案映射 PSS，640 KiB 是匿名 PSS。首次顯示時，映射的字型路徑從 2 增至 125。權限參數改用 Noto Sans CJK TC，程式碼區塊使用 Noto Sans Mono CJK TC，並在沒有待確認請求時清空工具名稱與參數。正式版維持 2 個字型檔。第 100 次對比啟動只增加 611 KiB，增幅減少 88.8%。檔案明細為 [原版 RSS](dialog-before.maps.csv)、[中間版 RSS](dialog-after.maps.csv) 與 [正式版 RSS](dialog-shared.maps.csv)，不可將單一映射 RSS 當成 PSS 相加。

正式版第 1 至 100 次關閉之間增加 48 KiB，最後 25 次兩端相同。測試結束檔案描述符回到 17。另用診斷版在每次收到請求、顯示視窗前取樣 Rust 全域配置器。[診斷資料](dialog-allocations.csv) 欄位依序為標記、請求序號、目前配置位元組、存活區塊數。第 66–75 與 91–100 次的中位數都是 903,512 bytes、3,320 個區塊。未見持續逐次累積的證據。計數器不含第三方原生配置和檔案映射，無法排除更長時間或其他輸入的洩漏。

## 真實 CLI 驗證

沿用 [原流程](memory-live.csv)，以安裝的 Claude Code 2.1.346 及隔離的本機模型端點跑三輪，各輪拒絕、允許各一次，檢查檔案與 CLI 回傳結果。第二次等待時 GUI PSS 中位數從 23.29 降至 18.74 MiB，CLI 從 130.34 變為 130.43 MiB。完成後 GUI 從 23.34 降至 18.75 MiB，CLI 退出。[優化後原始數據](memory-permission-optimized.csv)

## 重測目前版本

```sh
cargo build --release --locked
python3 tests/dialog_cycles.py target/current
KOMUGI_LIVE_TEST=1 python3 tests/measure_cli.py 3

# 選配的配置器計數，獨立於正式版本
cargo build --release --locked --features heap-probe
cp target/release/komugi-agent-workspace target/heap-probe
cargo build --release --locked
KOMUGI_TEST_EXE=target/heap-probe python3 tests/dialog_cycles.py target/probe 2>target/heap.log
```
