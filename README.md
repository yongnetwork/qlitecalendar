<p align="center">
  <strong>简体中文</strong> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.en.md">English</a>
</p>

# 轻点日历（Windows）

原生托盘日历：万年历、整点报时。第一阶段只做 Windows，`qd-core` / `qd-ui` 保持平台无关，以后给 macOS 复用。

安装包和便携版见 [Releases](https://github.com/yongnetwork/qlitecalendar/releases)。

## 界面预览

<p align="center">
  <img src="assets/screenshots/preview.png" alt="轻点日历界面预览：主面板、设置页与未来天气窗口" width="760">
</p>

## 编译

```powershell
# 第一次：下载便携工具链到 .toolchain（不需要管理员，不改系统设置，删掉文件夹即卸载）
powershell -ExecutionPolicy Bypass -File scripts\setup-toolchain.ps1

# 编译发布版：target\release\qingdian.exe
powershell -ExecutionPolicy Bypass -File scripts\build.ps1

# 先跑格式、clippy、单元测试，再编译
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check

# 真实启动 exe，检查托盘、菜单、单实例、内存、CPU（会短暂弹出托盘菜单）
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1
powershell -ExecutionPolicy Bypass -File scripts\smoke-prefs.ps1
```

已装 rustup + VS Build Tools 的电脑可以直接 `cargo build --release`（CI 用的就是这套）。

## 目录

| 目录 | 内容 |
|---|---|
| `crates/qd-core` | 纯逻辑：万年历、节假日、报时规则、设置 |
| `crates/qd-ui` | 平台无关界面：布局、交互，输出绘制指令 |
| `crates/qd-api` | 后端接口的请求与解析 |
| `crates/qd-win` | Windows 实现：托盘、窗口、渲染 |
| `crates/qd-mac` | macOS 实现（占位） |
| `apps/qingdian` | 主程序，图标、清单、版本信息 |
| `tools/render-spike` | M1 的渲染方式对比程序，不参与日常编译 |
| `tools/gen-almanac` | 从小程序生成万年历数据表，并核对两端一致 |
| `scripts` | 工具链安装、编译、生成图标 |

`scripts/*.ps1` 只写 ASCII：Windows PowerShell 5.1 会把无 BOM 的 UTF-8 读成乱码。

## 渲染方式：GDI

在 Win10 22H2 / i3-8100 / 1080p 上用 M3 的完整界面实测（内存是比空窗口多占的）：

| 方式 | 显示时 | 首帧 | 之后每帧 | 关闭后残留 |
|---|---|---|---|---|
| **GDI** | +0.9 MB | 3 ms | 2.9 ms | 0 |
| D2D 软件（位图） | +6.3 MB | 24 ms | 2.4 ms | +3.4 MB |
| D2D 软件（窗口） | +7.2 MB | 24 ms | 1.7 ms | +5.2 MB |
| D2D 硬件 | +10.5 MB | 112 ms | 1.2 ms | +7.5 MB |

几个影响速度的做法：

- 文字用字形编号直接输出，并按字体、颜色排序。`DrawTextW` 每次都走复杂文字排版，慢一倍多。
- 每次只重画有变化的部分（`DisplayList::damage`）；测试保证与整窗重画逐像素一致。
- 弹窗先隐身、不激活地显示，画好再现身，最后才取焦点：`ShowWindow` 同步激活要多花十几毫秒。

- `SetForegroundWindow` 被系统拒绝时会让窗口一直闪烁，隐藏后也不停，每秒唤醒两次；统一用 `util::take_foreground`。

- 圆角色块的内部整段填充，只有边角逐像素算覆盖率（`raster.rs`），否则几张大卡片会让打开慢 8 ms。

## 面板布局

`layout.rs` 有三档，弹出时用屏幕放得下的最大一档：

| 档 | 尺寸 | 用在 |
|---|---|---|
| 宽松 | 360×798，关闭天气时 360×662 | 1080p 的 100%、125% 缩放；各功能是独立卡片，天气最醒目 |
| 标准 | 360×620 | 1080p 的 150% 缩放、768 高的屏幕 |
| 紧凑 | 360×434 | 更小的屏幕 |

`scripts\smoke*.ps1` 的点击位置由 `scripts\positions.ps1` 直接问布局代码，改布局不用改脚本。

## Win11 毛玻璃

默认关闭，`qingdian.exe --glass` 打开（Win11 22H2 以上、系统开启了透明效果才生效）。透明合成的算法有测试，
但还没有在 Win11 真机上看过效果，确认之后再改成默认开启。
## 整点报时

- 到点时主进程启动自己的短命子进程 `qingdian.exe --chime <bell|cuckoo|voice|bell_voice> <时> <分> <音量>`，放完就退出。
  在主进程里放一次声音会永久多加载 29 个 DLL、工作集多 5 MB；语音更重（子进程约 10 MB）。
- 钟声、布谷是运行时算出来的（`chime/synth.rs`），没有音频素材。语音用系统的中文 SAPI，没有就退回钟声。
- 钟声+语音：钟声异步放出，最后一下敲响约 0.9 秒后开口，余音垫在语音下面，全程约 5 秒（整点）。
  没有中文语音时只响钟声。
- 报时的同时在鼠标所在屏幕正中弹出时间卡片，只有大字时间，不放标题、日期、星期、农历（用户要求）（`announce.rs`，画面在 `qd-ui/src/announce.rs`），背景 208×80，贴着数字留窄边（用户要求）：
  淡入 0.2 秒、停留 6 秒、淡出 0.6 秒，点一下提前关。不抢焦点、不进任务栏；到点才建窗口，消失即销毁。
  全屏或锁屏时不弹（即使没开"全屏时静音"，弹窗也会打断全屏游戏）。显示期间每 250 毫秒把自己放回置顶层最上面
  （用户要求：除了全屏都要在最前），别的"总在最前"窗口后开也盖不住它；中途有程序进了全屏就直接关掉。设置项 `chime_popup`，默认开；
  设置页和托盘菜单"屏幕中间显示时间"。试听、打开这个开关时也会弹一次给用户看。
- 过点超过 2 分钟不补报（睡眠唤醒、时钟往前跳）；同一个点 10 分钟内不重复（对时往回拨）。
- 设置存在 `%APPDATA%\QingDian\settings.ini`，不认识的键原样保留。
  环境变量 `QINGDIAN_DATA` 可以换目录，同时与正常运行的实例互不干扰，测试都用它。
- `scripts\chime-live.ps1` 等到真实的整点/半点，记录启动时刻和声卡输出。
## 设置、联网、子进程

- 设置页在弹窗里（右上角的滑块图标，或托盘菜单"设置…"）；首次运行弹出引导，只弹一次，开机自启时不弹。
- 默认快捷键 Ctrl+Alt+C。不用 Alt+Shift 开头的组合：那是系统切换输入法的键。
- 重复启动会让已在运行的实例弹出日历。
- 开机自启写当前用户的 Run 键；测试实例写到 `HKCU\Software\QingDian\Test`，绝不碰真正的启动项。
- 子进程（`helper.rs` 统一分派）：`--chime` 播放报时、`--fetch <年>` 联网、`--open <taskbar|update>` 打开设置或下载页。
  音频、WinHTTP、ShellExecute 都会常驻一批 DLL，所以全放在子进程里。
- 联网：每天一次、时间随机错开，失败按 1/2/4/8/16 小时退避；只拉放假安排和版本号，结果校验后存进
  `%APPDATA%\QingDian\cache`。接口在 `miniprogram-1/server/src/routes/desktop.ts`。
- 本地测试后端：`node tools\local-api\server.mjs 39118`，再设 `QINGDIAN_API=http://127.0.0.1:39118`
  （只有设了 `QINGDIAN_DATA` 的测试实例才认这个变量）。`scripts\smoke-prefs.ps1` 用它做完整测试。

## 皮肤

右键菜单"皮肤"里选：跟随系统（默认，按系统深浅色）、墨蓝、中国红、墨绿、纸张、纯黑（`skin = auto|navy|red|green|paper|black`）。
每套是一组固定配色，不分深浅（`qd-ui/src/theme.rs` 的 `of_skin`）；高对比度模式优先于皮肤。日历、预报窗口、报时卡片都换，
任务栏时钟不换（它跟着任务栏的深浅色，换了可能看不清）。加一套皮肤：`theme.rs` 加一组颜色并加进对比度测试，
`settings.rs` 的 `Skin` 加一项。`festival` 是每套的辅助色（节日名、预报窗口的链接和低温线），要和周末、调休、宜忌的颜色分得开。

## 替换系统时钟（Win10）

`taskbar.rs`：我们的窗口是系统时钟 `TrayClockWClass` 的子窗口，铺满它，在独立线程里运行。

任务栏时钟默认和系统时钟一样：第一行时间和星期（03:03 星期三），第二行日期（2026-12-09）；
时钟窄了先省星期，日期缩成 12/9（`qd-ui/src/bar.rs`）。第二行可选日期 / 农历 / 天气（`clock_line = date|lunar|weather`，
默认 date；旧版的 `clock_weather = on` 读作天气），在预报窗口"切换城市"里选。

时间默认 24 小时制（`clock_24h = on`，如 16:05、03:03，补零），不看系统格式。选 12 小时制时照用系统的 12 小时格式；
系统本身是 24 小时制就自己拼，"上午/下午"在前、AM/PM 在后。设置页"替换系统时钟"那一行开关左边选，立即生效。

- 为什么是子窗口：做成兄弟窗口时，托盘图标一闪烁，资源管理器就把系统时钟提到最前，每秒都要抢回来。
- 给系统时钟补了 `WS_CLIPCHILDREN`，退出时清掉。没有子窗口时它不起作用，崩溃残留也无害，下次正常退出会清。
- 透明度直接写进任务栏画面，底色就是任务栏原色；不用任何钩子，每分钟只醒一次。
- 跨进程父子窗口共享输入队列，所以时钟线程里不能做任何耗时的事；退出时主线程最多等它一秒收尾。
- 挂上时钟就收起托盘图标；时钟没了（资源管理器重启）图标立刻回来，收到 `TaskbarCreated` 再挂上。
- Win11 的时钟不是独立窗口，不支持，自动退回托盘图标。副显示器任务栏上的时钟也不替换。
- 测试实例默认不碰任务栏，`QINGDIAN_CLOCK=1` 才会；`scripts\smoke-clock.ps1` 在真实任务栏上测试，
  会短暂盖住系统时钟。运行时别碰鼠标键盘，否则弹窗失焦会自动关闭，造成误报。
## 天气

- 数据来自小程序后端已有的 `/api/weather`（高德），不带坐标就按网络位置定位城市，选了城市就带城市坐标。
- 城市选"自动"时，子进程先问 Windows 定位（`location.rs`，WinRT Geolocator，最多等 8 秒），换成 GCJ-02、
  取整到 0.01 度（约 1 公里）再发给后端，能精确到区县；用户关了定位、没有定位设备或国外，就退回按 IP。
  主进程只读注册表判断是否允许定位，不加载 WinRT。没开时天气页提示"去开启"（打开系统的位置设置）。
  测试实例默认不用定位，`QINGDIAN_LOCATION=1` 才用。
- 取数在子进程 `--weather <auto|纬度×100,经度×100>` 里，校验后存 `cache\weather.txt`（时间、地点、原文各一行）。
  没有天气现象的响应一律不收：港澳会返回空文字和 0 度。
- 平时不联网：打开日历时数据超过半小时才更新。只有任务栏第二行选了"天气"，才在后台每小时更新。
  超过 6 小时的数据不显示。
- 有天气时点日历上的天气，打开"未来天气"窗口（`qd-ui/src/forecast.rs` 画，`qd-win/src/forecast.rs` 管窗口）：
  横向 800×400：左栏是现在的天气、湿度、风，竖线右边是今天起最多 4 天（高德只给 4 天）的白天/夜间天气、
  高低温折线和风力。
  没有标题栏，空白处按住可拖，右上角关闭，不进任务栏、不置顶。
  "切换城市"不关窗口，在窗口里换成天气设置（内容和日历的天气页相同，由 `prefs::weather_sheet_in` 按窗口宽度
  每行 9 格重排）：左上角返回或 Esc 回一层，在预报页按 Esc 才关窗口；选好城市或"自动"回到预报，新城市的天气取回后换上。
  设置页上的改动放进队列、发 `WM_FORECAST_ACT` 交主窗口执行，主窗口改完再把新设置送回窗口。
  还没有天气时点天气照旧进日历的天气页。逐日预报来自后端响应的 `days`，老后端没有这个字段就显示"暂时没有未来几天的预报"。
- 日历设置页的"天气"只是一个开关（用户要求不放别的）；选城市、任务栏第二行都在预报窗口的"切换城市"里。
  `scripts\smoke-forecast.ps1` 测预报窗口（含窗口里的设置页）；`scripts\smoke-prefs.ps1` 经预报窗口选城市、用设置页开关关天气。
- 城市名单和坐标由 `tools/gen-cities` 生成（GeoNames，CC BY 4.0，天气页底部有署名）。自治州的驻地是明确指定的；
  按"附近人口最多"猜过，兴安盟会落到吉林白城。

## 你的程序正在运行时怎么编译

真实后端地址不在公开仓库里：写在 `scripts\local-api-base.txt`（一行，已被 git 忽略），`. .\scripts\env.ps1` 会把它设成
编译期变量 `QINGDIAN_API_BASE`。没有这个文件编出来的程序连的是占位域名，天气、节假日、检查更新都取不到。

正在运行的 exe 占着 `target\release`，编到别处再用 `$env:QD_EXE` 指给测试脚本：

```powershell
cargo build --release -p qingdian --target-dir target\next
$env:QD_EXE = "$pwd\target\next\release\qingdian.exe"
```

测完把 `target\release\qingdian.exe` 改名（运行中也可以改），再把新的复制过去，重启程序后生效。
正式版挂着任务栏时钟的时候，`smoke-clock.ps1` 不能跑，先退出正式版。
## 万年历数据

`crates/qd-core/src/calendar/data.rs` 由小程序的 `libs/lunar.js` 生成，约 20 KB，不手改。
没有用 `tyme4rs`：它会让 exe 增大约 157 KB，结果也会与小程序有出入。

每年 11 月国务院公布放假安排、小程序的 `lunar.js` 更新之后：

```powershell
node tools\gen-almanac\gen.cjs      # 重新生成数据表
node tools\gen-almanac\golden.cjs   # 重新生成标准答案（直接跑小程序的 almanac.ts，几分钟）
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check
```

两个脚本默认读 `..\miniprogram-1\miniprogram`，也可以传入别的目录。测试对不上时，
`cargo test -p qd-core --test golden -- --ignored --nocapture` 会逐行列出差异。

### 与香港天文台的已知差异

`check-hko.cjs` 用天文台 1901–2100 年的对照表核对过（2026-11-30）：72,715 天中 42 天不同，全部来自
小程序的 `lunar.js`，PC 端有意与小程序保持一致。

| 日期 | 天文台 | 小程序 / PC |
|---|---|---|
| 1912 小雪 | 11-23 | 11-22 |
| 1913 秋分 | 09-24 | 09-23 |
| 1917 大雪 | 12-07 | 12-08 |
| 1927 白露 | 09-08 | 09-09 |
| 1928 夏至 | 06-21 | 06-22 |
| 1979 大寒 | 01-21 | 01-20 |
| 2057 九月初一 | 09-28 | 09-29（因此 09-28 到 10-27 的农历日都差一天） |