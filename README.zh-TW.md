<p align="center">
  <a href="README.md">简体中文</a> · <strong>繁體中文</strong> · <a href="README.en.md">English</a>
</p>

# 輕點日曆（Windows）

原生系統匣日曆：萬年曆、整點報時、天氣預報。第一階段先支援 Windows，`qd-core` / `qd-ui` 保持平台無關，後續方便讓 macOS 共用。

安裝包與可攜版請見 [Releases](https://github.com/yongnetwork/qlitecalendar/releases)。

## 介面預覽

<p align="center">
  <img src="assets/screenshots/preview.png" alt="輕點日曆介面預覽：主面板、設定頁與未來天氣視窗" width="760">
</p>

## 編譯

```powershell
# 第一次：下載可攜工具鏈到 .toolchain（不需系統管理員權限、不修改系統設定，刪除資料夾即可移除）
powershell -ExecutionPolicy Bypass -File scripts\setup-toolchain.ps1

# 編譯發佈版：target\release\qingdian.exe
powershell -ExecutionPolicy Bypass -File scripts\build.ps1

# 先執行格式檢查、clippy、單元測試，再編譯
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check

# 打包 Inno Setup 安裝檔與可攜版 Zip 至 dist\
powershell -ExecutionPolicy Bypass -File scripts\package.ps1

# 實際啟動 exe，檢查系統匣、選單、單一實例、記憶體與 CPU（會短暫彈出系統匣選單）
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1
powershell -ExecutionPolicy Bypass -File scripts\smoke-prefs.ps1
```

已安裝 rustup + VS Build Tools 的電腦可直接執行 `cargo build --release`（CI 使用的也是這套）。

## 目錄結構

| 目錄 | 內容 |
|---|---|
| `crates/qd-core` | 純邏輯：萬年曆、節假日、報時規則、設定 |
| `crates/qd-ui` | 平台無關介面：版面配置、互動，輸出繪製指令 |
| `crates/qd-api` | 後端介面的請求組裝與回應解析 |
| `crates/qd-win` | Windows 實作：系統匣、視窗、GDI 繪製 |
| `crates/qd-mac` | macOS 實作（佔位） |
| `apps/qingdian` | 主程式，圖示、資訊清單、版本資訊 |
| `tools/render-spike` | M1 的繪製方式對比程式，不參與日常編譯 |
| `tools/gen-almanac` | 從小程式產生萬年曆資料表，並核對兩端一致 |
| `scripts` | 工具鏈安裝、編譯、打包、圖示產生與煙霧測試 |
| `installer` | Inno Setup 安裝檔腳本 |

`scripts/*.ps1` 僅使用 ASCII 字元：Windows PowerShell 5.1 會將無 BOM 的 UTF-8 讀成亂碼。

## 繪製方式：GDI

在 Win10 22H2 / i3-8100 / 1080p 上使用 M3 的完整介面實測（記憶體為相較空視窗多佔用的部分）：

| 方式 | 顯示時 | 首幀 | 之後每幀 | 關閉後殘留 |
|---|---|---|---|---|
| **GDI** | +0.9 MB | 3 ms | 2.9 ms | 0 |
| D2D 軟體（點陣圖） | +6.3 MB | 24 ms | 2.4 ms | +3.4 MB |
| D2D 軟體（視窗） | +7.2 MB | 24 ms | 1.7 ms | +5.2 MB |
| D2D 硬體 | +10.5 MB | 112 ms | 1.2 ms | +7.5 MB |

幾個影響效能的作法：

- 文字直接以字形索引輸出，並依字型、顏色排序。`DrawTextW` 每次都走完整複雜文字排版，慢了一倍以上。
- 每次只重繪有變動的區域（`DisplayList::damage`）；測試確保與整視窗重繪逐像素一致。
- 彈窗先隱藏且不啟用地顯示，畫好再顯現，最後才取得焦點：`ShowWindow` 同步啟用會多花十幾毫秒。
- `SetForegroundWindow` 被系統拒絕時會讓視窗一直閃爍，隱藏後仍持續喚醒（每秒兩次）；統一改用 `util::take_foreground`。
- 圓角色塊的內部採整段填滿，僅邊角逐像素計算覆蓋率（`raster.rs`），否則幾張大卡片會讓開啟慢 8 ms。

## 面板版面配置

`layout.rs` 提供三種尺寸檔位，彈出時選用螢幕放得下的最大一檔：

| 檔位 | 尺寸 | 用途 |
|---|---|---|
| 寬鬆 | 360×798，關閉天氣時 360×662 | 1080p 的 100%、125% 縮放；各功能為獨立卡片，天氣最醒目 |
| 標準 | 360×620 | 1080p 的 150% 縮放、768 高的螢幕 |
| 緊湊 | 360×434 | 更小的螢幕 |

`scripts\smoke*.ps1` 的點擊位置透過 `scripts\positions.ps1` 直接詢問版面程式碼，調整版面不需修改腳本。

## Win11 毛玻璃效果

預設關閉，執行 `qingdian.exe --glass` 開啟（需 Win11 22H2 以上且系統已開啟透明效果）。透明合成演算法已有測試，待在 Win11 實機確認效果後再改為預設開啟。

## 整點報時

- 到點時主程式啟動短生命週期子行程 `qingdian.exe --chime <bell|cuckoo|voice|bell_voice> <時> <分> <音量>`，播放完畢即結束。在主程式播放一次聲音會永久多載入 29 個 DLL、工作集多 5 MB；語音更重（子行程約 10 MB）。
- 鐘聲與布穀聲在執行期即時合成（`chime/synth.rs`），不含音訊素材。語音使用系統的中文 SAPI，若無則退回鐘聲。
- 鐘聲＋語音：鐘聲非同步播放，最後一響約 0.9 秒後開口播報，餘音襯於語音下方，全程約 5 秒（整點）。無中文語音時僅響鐘聲。
- 報時同時在滑鼠所在螢幕正中央彈出時間卡片，僅顯示大字時間，不放標題、日期、星期、農曆（使用者需求）（`announce.rs`，畫面於 `qd-ui/src/announce.rs`），背景 208×80，貼著數字只留窄邊（使用者需求）：淡入 0.2 秒、停留 6 秒、淡出 0.6 秒，點一下可提前關閉。不搶焦點、不進工作列；到點才建視窗，消失即銷毀。全螢幕或鎖定畫面時不彈出（避免打斷全螢幕遊戲）。顯示期間每 250 毫秒將自己放回置頂層最上方，之後才開啟的「永遠在最上層」視窗也蓋不住；若中途有程式進入全螢幕則立即關閉。設定項 `chime_popup` 預設開啟，設定頁與系統匣選單提供「螢幕中間顯示時間」，試聽或開啟此開關時也會彈出預覽一次。
- 過點超過 2 分鐘不補報（休眠喚醒、系統時間往前跳）；同一時間點 10 分鐘內不重複（校時往回調）。
- 設定儲存於 `%APPDATA%\QingDian\settings.ini`，不認識的鍵會原樣保留。環境變數 `QINGDIAN_DATA` 可指定獨立目錄，與正式執行的實例互不干擾，測試皆使用此方式隔離。
- `scripts\chime-live.ps1` 會等待真實整點/半點，記錄啟動時刻與音效卡輸出。

## 設定、連線與子行程

- 設定頁位於彈窗內（右上角滑桿圖示，或系統匣選單「設定…」）；首次執行會彈出引導（僅一次，開機自啟時不彈）。
- 預設全域快速鍵為 `Ctrl+Alt+C`，避開 `Alt+Shift` 開頭（系統切換輸入法常用組合）。
- 重複啟動會喚起已在執行的實例彈出日曆。
- 開機自啟寫入目前使用者的 `Run` 登錄機碼；測試實例寫入 `HKCU\Software\QingDian\Test`，絕不碰正式啟動項。
- 子行程（由 `helper.rs` 統一分派）：`--chime` 播放報時、`--fetch <年>` 連線更新、`--open <taskbar|datetime|location|update>` 開啟系統設定或下載頁。音訊、WinHTTP、ShellExecute 皆會常駐一批 DLL，因此全部分離到短命子行程中。
- 連線更新：每天一次且時間隨機錯開，失敗依 1/2/4/8/16 小時退避；僅抓取放假安排與版本資訊，驗證後存進 `%APPDATA%\QingDian\cache`。介面定義於 `miniprogram-1/server/src/routes/desktop.ts`。
- 本機測試後端：`node tools\local-api\server.mjs 39118`，搭配 `QINGDIAN_API=http://127.0.0.1:39118`（僅在設定了 `QINGDIAN_DATA` 的測試實例生效）。`scripts\smoke-prefs.ps1` 用其完成整合測試。
- 公開倉庫發佈版本預設後端位址佔位為 `https://api.example.com`，編譯時可透過環境變數 `QINGDIAN_API_BASE` 指定實際後端網址。

## 皮膚

於右鍵選單「皮膚」中選擇：跟隨系統（預設，依系統深淺色）、墨藍、中國紅、墨綠、紙張、純黑（`skin = auto|navy|red|green|paper|black`）。

- 每套為一組固定配色，不分深淺（`qd-ui/src/theme.rs` 的 `of_skin`）；高對比模式優先於皮膚。
- 日曆、預報視窗、報時卡片皆會套用；工作列時鐘不套用（它跟隨工作列的深淺色，換色後可能看不清楚）。
- 新增一套皮膚：在 `theme.rs` 加入一組顏色並納入對比度測試，再於 `settings.rs` 的 `Skin` 增加一項。`festival` 是每套的輔助色（節日名稱、預報視窗的連結與低溫線），須與週末、調休、宜忌的顏色有所區別。

## 取代系統時鐘（Win10）

`taskbar.rs`：本程式視窗作為系統時鐘 `TrayClockWClass` 的子視窗鋪滿覆蓋，並在獨立執行緒中運行。

工作列時鐘預設與系統時鐘相同：第一行為時間與星期（`03:03 星期三`），第二行為日期（`2026-12-09`）；空間不足時先省略星期，日期縮短為 `12/9`（`qd-ui/src/bar.rs`）。第二行可選日期／農曆／天氣（`clock_line = date|lunar|weather`，預設 `date`；舊版的 `clock_weather = on` 視為天氣），於預報視窗的「切換城市」中選擇。

時間預設為 24 小時制並補零（`clock_24h = on`，如 `16:05`、`03:03`），不隨系統格式變動。選擇 12 小時制時套用系統的 12 小時格式；若系統本身為 24 小時制則自行拼接（「上午/下午」在前、AM/PM 在後），於設定頁「替換系統時鐘」該行開關左側選擇並即時生效。

- **為何採用子視窗**：若做成兄弟視窗，系統匣圖示一閃爍，檔案總管就會把系統時鐘推到最前，導致每秒都要搶回 Z 軸順序。
- 為系統時鐘補上 `WS_CLIPCHILDREN`，結束時清除（沒有子視窗時無作用，異常結束殘留亦無害，下次正常離開會清除）。
- 透明度直接寫入工作列畫面，底色即為工作列原色；不使用任何系統鉤子，每分鐘僅喚醒一次。
- 跨行程父子視窗共用輸入佇列，因此時鐘執行緒內絕不執行任何耗時操作；結束時主執行緒最多等待 1 秒收尾。
- 掛上時鐘後會收起系統匣圖示；若時鐘消失（檔案總管重啟）圖示立刻恢復，收到 `TaskbarCreated` 後再重新掛上。
- Win11 的工作列時鐘並非獨立 Win32 視窗，不支援替換，會自動退回系統匣圖示。副螢幕工作列上的時鐘亦不替換。
- 測試實例預設不碰工作列，除非指定 `QINGDIAN_CLOCK=1`；`scripts\smoke-clock.ps1` 會在真實工作列上測試並短暫覆蓋系統時鐘（執行期間請勿操作滑鼠鍵盤，避免彈窗失焦自動關閉）。

## 天氣

- 資料來自後端 `/api/weather`：未帶座標時依網路 IP 定位城市，已選城市則帶入城市座標。
- 城市選為「自動」時，子行程先詢問 Windows 定位（`location.rs`，WinRT `Geolocator`，最多等待 8 秒），轉為 GCJ-02 並四捨五入至 0.01 度（約 1 公里）後送給後端，可精確至區縣；若使用者關閉定位、無定位裝置或位於海外，則退回 IP 定位。主行程僅讀取登錄檔確認是否允許定位，不載入 WinRT；測試實例預設不用定位，需設 `QINGDIAN_LOCATION=1`。
- 取數於子行程 `--weather <auto|緯度×100,經度×100>` 執行，驗證後存為 `cache\weather.txt`（時間、地點、原始內容各一行）。無天氣現象的回應一律拒收。
- 平時不背景連線：開啟日曆時資料超過半小時才更新；僅在工作列第二行選為「天氣」時，才於背景每小時更新。超過 6 小時的資料不顯示。
- 有天氣資料時點擊日曆上的天氣區塊，可開啟「未來天氣」視窗（`qd-ui/src/forecast.rs` 繪製，`qd-win/src/forecast.rs` 管理視窗）：橫向 800×400，左欄為目前天氣、濕度、風力，豎線右側為今日起最多 4 天的日間/夜間天氣、高低溫折線與風力。無標題列、空白處可拖曳、右上角關閉、不進工作列且不置頂；點「切換城市」可在同視窗內切換為天氣設定頁，按返回或 `Esc` 回到上一層，於預報頁按 `Esc` 關閉視窗；選好城市或「自動」後會回到預報頁。
- 日曆設定頁中的「天氣」僅提供單一總開關；選城市與工作列第二行皆位於預報視窗的「切換城市」內。`scripts\smoke-forecast.ps1` 與 `scripts\smoke-prefs.ps1` 涵蓋預報視窗與城市選擇測試。
- 城市名單與座標由 `tools/gen-cities` 產生（GeoNames，CC BY 4.0，天氣頁底部附有署名）。自治州駐地採明確指定，避免依附近人口最多推斷時出現偏差。

## 程式執行中如何重新編譯

真實後端位址不在公開倉庫中：請寫入 `scripts\local-api-base.txt`（一行，已由 git 忽略），`. .\scripts\env.ps1` 會將其設為編譯期變數 `QINGDIAN_API_BASE`。缺少此檔案時，編譯出的程式只會連到佔位網域，無法取得天氣、節假日與更新資訊。

若執行中的 `exe` 佔用了 `target\release`，可編譯至其他目標目錄並透過 `$env:QD_EXE` 指定給測試腳本：

```powershell
cargo build --release -p qingdian --target-dir target\next
$env:QD_EXE = "$pwd\target\next\release\qingdian.exe"
```

測試完成後將執行中的 `target\release\qingdian.exe` 重新命名（執行中亦可改名），再將新檔案複製過去並重啟程式即可。正式版掛載工作列時鐘時無法執行 `smoke-clock.ps1`，需先退出正式版。

## 萬年曆資料

`crates/qd-core/src/calendar/data.rs` 由小程式的 `libs/lunar.js` 產生，約 20 KB，不手動修改。未採用 `tyme4rs` 是因為它會使執行檔增加約 157 KB，且計算結果與小程式略有出入。

每年 11 月國務院公佈放假安排、小程式的 `lunar.js` 更新後：

```powershell
node tools\gen-almanac\gen.cjs      # 重新產生資料表
node tools\gen-almanac\golden.cjs   # 重新產生標準答案（直接執行小程式的 almanac.ts，需數分鐘）
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check
```

兩個腳本預設讀取 `..\miniprogram-1\miniprogram`，亦可傳入其他目錄。若測試比對不一致，執行 `cargo test -p qd-core --test golden -- --ignored --nocapture` 可逐行印出差異。

### 與香港天文台的已知差異

`check-hko.cjs` 已以香港天文台 1901–2100 年對照表核對（2026-11-30）：72,715 天中有 42 天不同，全部來自小程式的 `lunar.js`，桌面端刻意與小程式保持一致：

| 日期 | 天文台 | 小程式 / PC |
|---|---|---|
| 1912 小雪 | 11-23 | 11-22 |
| 1913 秋分 | 09-24 | 09-23 |
| 1917 大雪 | 12-07 | 12-08 |
| 1927 白露 | 09-08 | 09-09 |
| 1928 夏至 | 06-21 | 06-22 |
| 1979 大寒 | 01-21 | 01-20 |
| 2057 九月初一 | 09-28 | 09-29（因此 09-28 到 10-27 的農曆日皆差一天） |
