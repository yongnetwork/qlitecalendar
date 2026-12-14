<p align="center">
  <a href="README.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <strong>English</strong>
</p>

# QLiteCalendar (轻点日历) — Windows

Native system tray calendar featuring a Chinese perpetual almanac, hourly chimes, and weather forecast. Phase 1 targets Windows, while keeping `qd-core` and `qd-ui` platform-agnostic for future macOS reuse.

Installer and portable builds are available on [Releases](https://github.com/yongnetwork/qlitecalendar/releases).

## Preview

<p align="center">
  <img src="assets/screenshots/preview.png" alt="QLiteCalendar UI preview: main calendar popup, settings, and 4-day weather forecast" width="760">
</p>

## Build

```powershell
# First time: download the portable toolchain into .toolchain (no admin required, no system changes; delete the folder to uninstall)
powershell -ExecutionPolicy Bypass -File scripts\setup-toolchain.ps1

# Build release binary: target\release\qingdian.exe
powershell -ExecutionPolicy Bypass -File scripts\build.ps1

# Run fmt, clippy, and unit tests before building
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check

# Package Inno Setup installer and portable zip into dist\
powershell -ExecutionPolicy Bypass -File scripts\package.ps1

# Launch the real exe to verify tray icon, menu, single instance, memory, and CPU (briefly opens the tray menu)
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1
powershell -ExecutionPolicy Bypass -File scripts\smoke-prefs.ps1
```

On machines with `rustup` + Visual Studio Build Tools installed, you can directly run `cargo build --release` (this is what CI uses).

## Directory Structure

| Directory | Contents |
|---|---|
| `crates/qd-core` | Platform-independent logic: perpetual calendar, holidays, chime rules, settings |
| `crates/qd-ui` | Platform-independent UI: layout, interaction, emits draw commands |
| `crates/qd-api` | Backend API request construction and response parsing |
| `crates/qd-win` | Windows backend: tray icon, windows, GDI rendering |
| `crates/qd-mac` | macOS backend (placeholder) |
| `apps/qingdian` | Main executable, icon, manifest, version resources |
| `tools/render-spike` | M1 rendering benchmark prototype (not part of regular builds) |
| `tools/gen-almanac` | Generates almanac lookup tables from the mini-program and verifies parity |
| `scripts` | Toolchain setup, build, packaging, icon generation, and smoke tests |
| `installer` | Inno Setup installer script |

> Note: Keep `scripts/*.ps1` ASCII-only—Windows PowerShell 5.1 misreads UTF-8 files without a BOM.

## Rendering: GDI

Measured on Win10 22H2 / i3-8100 / 1080p with the full M3 UI (memory values are overhead above an empty window):

| Backend | While Shown | First Frame | Subsequent Frames | Residual After Close |
|---|---|---|---|---|
| **GDI** | +0.9 MB | 3 ms | 2.9 ms | 0 |
| D2D Software (Bitmap) | +6.3 MB | 24 ms | 2.4 ms | +3.4 MB |
| D2D Software (Window) | +7.2 MB | 24 ms | 1.7 ms | +5.2 MB |
| D2D Hardware | +10.5 MB | 112 ms | 1.2 ms | +7.5 MB |

Key techniques for rendering speed:

- Text is drawn directly by glyph index, sorted by font and color. `DrawTextW` goes through full complex text shaping on every call and is more than twice as slow.
- Only changed regions are repainted (`DisplayList::damage`); tests verify pixel-for-pixel equivalence against a full redraw.
- The popup is shown hidden and unactivated first, painted, revealed, and focused last—calling `ShowWindow` with synchronous activation adds over 10 ms.
- When `SetForegroundWindow` is rejected by the OS, the window flashes continuously even after hiding, waking twice per second; all focus handling goes through `util::take_foreground`.
- Rounded rectangles fill interior spans directly and only compute per-pixel coverage on the corners (`raster.rs`), avoiding an ~8 ms hit across large cards.

## Panel Layout

`layout.rs` defines three size tiers and picks the largest one that fits the screen on open:

| Tier | Dimensions | Target |
|---|---|---|
| Roomy | `360×798` (`360×662` with weather off) | 1080p at 100% / 125% scaling; each section is a separate card, weather stands out |
| Standard | `360×620` | 1080p at 150% scaling, or 768px-tall displays |
| Compact | `360×434` | Smaller displays |

Click coordinates in `scripts\smoke*.ps1` are queried directly from the layout code via `scripts\positions.ps1`, so layout tweaks do not require updating test scripts.

## Windows 11 Glass Effect

Disabled by default; pass `qingdian.exe --glass` to enable (takes effect on Windows 11 22H2+ with system transparency enabled). Alpha compositing is covered by tests, and will be enabled by default after verification on physical Win11 hardware.

## Hourly Chime

- On the hour/half-hour, the main process spawns a short-lived helper subprocess `qingdian.exe --chime <bell|cuckoo|voice|bell_voice> <hour> <min> <volume>` and exits once playback finishes. Playing audio in the main process permanently loads 29 extra DLLs and adds ~5 MB working set; speech synthesis is even heavier (~10 MB in the subprocess).
- Bell and cuckoo tones are synthesized at runtime (`chime/synth.rs`) with zero bundled audio assets. Voice announcements use the system Chinese SAPI voice and fall back to the bell if unavailable.
- Bell + voice: the bell plays asynchronously, speech starts ~0.9s after the final strike over the lingering resonance (~5s total on the hour). Plays only the bell if no Chinese voice is installed.
- Simultaneously displays a centered time card on the monitor containing the cursor with large-font time only (`announce.rs`, layout in `qd-ui/src/announce.rs`), on a compact 208×80 background that fits closely around the digits: 0.2s fade-in, 6s hold, 0.6s fade-out, click to dismiss early. Never steals focus or enters the taskbar; the window is created on demand and destroyed on close. Suppressed during full-screen apps or lock screen. While visible it returns to the top of the topmost band every 250 ms, so always-on-top windows opened later cannot cover it; if an app goes full screen in the meantime, the card closes immediately. Controlled by `chime_popup` (on by default; also shown on preview or toggle).
- Missed chimes older than 2 minutes (e.g., sleep wake or forward clock jump) are skipped; the same slot will not repeat within 10 minutes (e.g., backward clock sync).
- Settings are stored in `%APPDATA%\QingDian\settings.ini` with unknown keys preserved. Setting `QINGDIAN_DATA` redirects the data directory so tests never touch live settings.
- `scripts\chime-live.ps1` waits for a real hour/half-hour mark and records launch timing and audio output.

## Settings, Networking & Subprocesses

- Settings open inside the popup (top-right sliders icon or tray menu "Settings…"); first launch shows an onboarding page once (skipped on `--autostart`).
- Default global hotkey is `Ctrl+Alt+C` (avoids `Alt+Shift` prefixes reserved for input method switching).
- Launching a second instance asks the running instance to pop up the calendar.
- Autostart writes to the current user's `Run` registry key; test instances write to `HKCU\Software\QingDian\Test` and never modify real startup entries.
- Subprocesses (dispatched in `helper.rs`): `--chime` plays chimes, `--fetch <year>` refreshes network caches, and `--open <taskbar|datetime|location|update>` opens Windows settings or the update page. Audio, WinHTTP, and `ShellExecute` each keep DLLs resident, so all of them are isolated into short-lived helpers.
- Networking: runs once per day at a randomized offset, backing off by 1/2/4/8/16 hours on failure; fetches only holiday schedules and release version info, validated and cached under `%APPDATA%\QingDian\cache`.
- Local mock/dev backend: `node tools\local-api\server.mjs 39118` with `QINGDIAN_API=http://127.0.0.1:39118` (only honored when `QINGDIAN_DATA` is set). Used by `scripts\smoke-prefs.ps1`.
- Release builds default the API base to `https://api.example.com` in the public repo and accept a custom endpoint at compile time via `QINGDIAN_API_BASE`.

## Skins

Pick one from the tray menu under "皮肤" (Skin): follow the system (default, light or dark), navy, Chinese red, dark green, paper, or pure black (`skin = auto|navy|red|green|paper|black`).

- Each skin is a single fixed palette with no light/dark variants (`of_skin` in `qd-ui/src/theme.rs`). High contrast mode takes precedence over skins.
- Skins apply to the calendar, the forecast window, and the chime card. The taskbar clock is not skinned: it follows the taskbar's light/dark mode, and other colors could be unreadable there.
- To add a skin, add a palette to `theme.rs`, include it in the contrast test, and add a variant to `Skin` in `settings.rs`. `festival` is each skin's secondary color (festival names, plus links and the low-temperature line in the forecast window) and must stay distinguishable from the weekend, makeup-workday, and auspicious/inauspicious colors.

## Replacing the System Clock (Windows 10)

`taskbar.rs`: replaces the taskbar clock by creating a child window inside `TrayClockWClass` on a dedicated thread.

By default it looks like the system clock: time and weekday on the first line (`03:03 星期三`), date on the second (`2026-12-09`). When space is tight, the weekday is dropped and the date shortens to `12/9` (`qd-ui/src/bar.rs`). The second line can show the date, the lunar date, or the weather (`clock_line = date|lunar|weather`, default `date`; the older `clock_weather = on` is read as `weather`), chosen under "Switch city" in the forecast window.

Time defaults to 24-hour format with a leading zero (`clock_24h = on`, e.g. `16:05`, `03:03`), independent of system format. When 12-hour format is selected, it follows the system's 12-hour pattern (or constructs AM/PM automatically if the OS uses 24-hour format), toggled directly on the "Replace system clock" row.

- **Why a child window**: when implemented as a sibling window, Explorer raises the native clock back to the top whenever any tray icon flashes, causing a constant Z-order fight.
- Adds `WS_CLIPCHILDREN` to the system clock window and clears it on exit (harmless if left over on crash, cleared on next clean exit).
- Paints directly onto the taskbar backdrop alpha without global hooks, waking only once per minute.
- Cross-process parent/child windows share an input queue, so the clock thread never performs blocking work; on exit the main thread waits at most 1 second for teardown.
- Hides the tray icon while attached to the clock; if Explorer restarts, the tray icon returns immediately and reattaches upon receiving `TaskbarCreated`.
- Windows 11's taskbar clock is not a standalone Win32 window, so replacement is unsupported there and automatically falls back to the tray icon. Secondary monitor taskbars are not replaced.
- Test instances do not touch the real taskbar unless `QINGDIAN_CLOCK=1` is set; `scripts\smoke-clock.ps1` tests against the live taskbar.

## Weather

- Powered by `/api/weather`: queries by IP when no coordinates are given, or by coordinates when a city is selected.
- When city is set to "Auto", the subprocess queries Windows Location (`location.rs`, WinRT `Geolocator`, up to 8s timeout), converts to GCJ-02, and rounds to 0.01° (~1 km) for district-level accuracy; falls back to IP lookup if location is disabled, unavailable, or outside coverage. The main process only reads the registry to check location permission without loading WinRT (`QINGDIAN_LOCATION=1` enables it in tests).
- Fetched in subprocess `--weather <auto|lat*100,lon*100>`, validated and stored in `cache\weather.txt` (timestamp, location, raw payload). Empty weather descriptions are rejected.
- No background polling by default: opening the calendar refreshes if data is older than 30 minutes; hourly background updates run only when the second taskbar line is set to show weather. Data older than 6 hours is hidden.
- Clicking the weather card opens the 800×400 "Forecast" window (`qd-ui/src/forecast.rs` + `qd-win/src/forecast.rs`) showing current conditions on the left and up to 4 days of day/night icons, high/low temperature curves, and wind on the right. Borderless, draggable, not shown in taskbar or always-on-top; "Switch city" opens the weather settings inside the same window. The back button or `Esc` goes back one level, and `Esc` on the forecast page closes the window. Picking a city or "Auto" returns to the forecast.
- "Weather" on the calendar's settings page is a plain on/off switch. The city and the second taskbar line are both set under "Switch city" in the forecast window.
- City list and coordinates are generated by `tools/gen-cities` from GeoNames (CC BY 4.0, attributed at the bottom of the weather settings page). `scripts\smoke-forecast.ps1` and `scripts\smoke-prefs.ps1` cover the forecast window and city picker end-to-end.

## Building While the App Is Running

The real backend address is not in the public repo. Put it in `scripts\local-api-base.txt` (one line, git-ignored), and `. .\scripts\env.ps1` sets it as the compile-time variable `QINGDIAN_API_BASE`. Builds without it talk to the placeholder domain and get no weather, holidays, or update checks.

If a running `qingdian.exe` locks `target\release`, compile to an alternate target directory and point test scripts via `$env:QD_EXE`:

```powershell
cargo build --release -p qingdian --target-dir target\next
$env:QD_EXE = "$pwd\target\next\release\qingdian.exe"
```

After testing, rename the running `target\release\qingdian.exe` (Windows allows renaming a running executable), copy the new binary into place, and restart the app. Exit the live app before running `smoke-clock.ps1` if it is currently replacing the taskbar clock.

## Perpetual Almanac Data

`crates/qd-core/src/calendar/data.rs` (~20 KB) is generated from the companion mini-program's `libs/lunar.js` and should not be edited by hand. Using `tyme4rs` was avoided because it adds ~157 KB to the binary and diverges slightly from the mini-program.

Each November after the State Council publishes the next year's holiday schedule and `lunar.js` is updated:

```powershell
node tools\gen-almanac\gen.cjs      # regenerate lookup tables
node tools\gen-almanac\golden.cjs   # regenerate golden expectations (runs almanac.ts, takes a few minutes)
powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check
```

Both scripts default to `..\miniprogram-1\miniprogram` (or accept a custom path). If tests disagree, `cargo test -p qd-core --test golden -- --ignored --nocapture` prints line-by-line diffs.

### Known Differences vs. Hong Kong Observatory (HKO)

`check-hko.cjs` cross-checked 72,715 days across 1901–2100 against HKO's official tables (2026-11-30): 42 days differ, all inherited from `lunar.js`, kept intentionally to stay consistent with the mini-program:

| Date | HKO | Mini-Program / Desktop |
|---|---|---|
| 1912 Minor Snow (小雪) | 11-23 | 11-22 |
| 1913 Autumn Equinox (秋分) | 09-24 | 09-23 |
| 1917 Major Snow (大雪) | 12-07 | 12-08 |
| 1927 White Dew (白露) | 09-08 | 09-09 |
| 1928 Summer Solstice (夏至) | 06-21 | 06-22 |
| 1979 Major Cold (大寒) | 01-21 | 01-20 |
| 2057 Lunar 9th Month Day 1 | 09-28 | 09-29 (shifts lunar days from 09-28 to 10-27 by 1 day) |
