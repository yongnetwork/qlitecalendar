//! 隐藏主窗口和消息循环。没有消息、没到点时线程完全休眠，不占 CPU。

use std::cell::{Cell, RefCell};
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use qd_core::calendar::Holidays;
use qd_core::chime::{Context, Scheduler, Slot, Sound};
use qd_core::settings::{Change, ClockLine, Settings};
use qd_core::weather::{CityId, MAX_AGE_MS};
use qd_core::Date;
use qd_ui::placement::IRect;
use qd_ui::view::Page;
use qd_ui::{Act, Key, Prefs, Status, Update};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WAIT_FAILED,
    WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, INFINITE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
    VK_UP,
};
use windows_sys::Win32::UI::Shell::{NINF_KEY, NIN_SELECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GetWindowThreadProcessId, KillTimer, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetTimer,
    TranslateMessage, MSG, MWMO_INPUTAVAILABLE, PBT_APMRESUMEAUTOMATIC, PM_REMOVE, QS_ALLINPUT,
    WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_POWERBROADCAST, WM_QUIT,
    WM_SETTINGCHANGE, WM_SYSKEYDOWN, WM_TIMECHANGE, WM_TIMER, WNDCLASSW,
};

use crate::chime::{fullscreen, locked};
use crate::clock::{self, Timer};
use crate::fetch::{random, Plan, WeatherPlan};
use crate::forecast::{self, WM_FORECAST_ACT};
use crate::helper::{self, Helper};
use crate::menu::{self, Command};
use crate::player::{has_chinese_voice, Request};
use crate::popup::Popup;
use crate::taskbar::{self, TaskbarClock, WM_CLOCK};
use crate::tray::{Tray, WM_TRAY};
use crate::util::wide;
use crate::{announce, autostart, hotkey, location, look, net, open, store};

const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
/// 在 Win32_UI_Controls 里，值固定
const WM_MOUSELEAVE: u32 = 0x02A3;
const WHEEL_DELTA: f32 = 120.0;
/// 重复启动时，后来的进程请已在运行的弹出日历
const WM_SHOW: u32 = WM_APP + 2;
/// 首次运行稍等一下再弹引导，等托盘图标就位
const TIMER_WELCOME: usize = 1;
const CLASS: &str = "QingDian.Calendar.Main";

struct App {
    hwnd: HWND,
    tray: Tray,
    /// 替换系统时钟的窗口。有它时不再显示托盘图标
    bar: RefCell<Option<TaskbarClock>>,
    popup: Popup,
    timer: Timer,
    today: Cell<Date>,
    holidays: RefCell<Rc<Holidays>>,
    settings: RefCell<Settings>,
    status: RefCell<Status>,
    scheduler: RefCell<Scheduler>,
    /// 播放报时
    player: Helper,
    /// 联网
    fetcher: Helper,
    plan: RefCell<Plan>,
    /// 这次联网是用户点的"检查更新"
    asked: Cell<bool>,
    /// 取天气
    forecaster: Helper,
    weather_plan: RefCell<WeatherPlan>,
    /// 手里的天气是什么时候取得的
    weather_at: Cell<Option<i64>>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
    static WM_TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// 借出一份引用再用，避免弹菜单时（内部会跑消息循环）重入造成 RefCell 冲突。
fn app() -> Option<Rc<App>> {
    APP.with(|a| a.borrow().clone())
}

impl App {
    fn holidays(&self) -> Rc<Holidays> {
        self.holidays.borrow().clone()
    }

    fn prefs(&self) -> Prefs {
        Prefs { settings: self.settings.borrow().clone(), status: self.status.borrow().clone() }
    }

    /// 定时器到点、改时间、睡眠唤醒：该报时就报时，核对日期，该联网就联网，再约下一次
    fn on_wake(&self) {
        let (utc, mono, now) = clock::instant();
        let half = self.settings.borrow().chime.half_hour;
        let slot = self.scheduler.borrow_mut().wake(utc, mono, now, half);
        if let Some(slot) = slot {
            self.chime(slot);
        }
        let today = clock::today();
        let old = self.today.replace(today);
        if old.year != today.year {
            self.holidays.replace(Rc::new(store::holidays(today.year)));
        }
        if old != today {
            self.redraw();
        }
        self.plan.borrow_mut().clock_moved(utc);
        if self.plan.borrow().is_due(utc) && self.fetcher.handle().is_none() {
            self.start_fetch(false);
        }
        if self.hourly_weather(utc).is_some_and(|due| utc >= due) {
            self.start_weather();
        }
        // 太旧的不再显示
        if self.weather_at.get().is_some_and(|t| !(0..MAX_AGE_MS).contains(&(utc - t))) {
            self.load_weather();
        }
        self.arm();
    }

    fn weather_key(&self) -> String {
        net::weather_key(self.settings.borrow().city.and_then(CityId::location))
    }

    /// 从缓存读出当前城市的天气，交给界面和任务栏
    fn load_weather(&self) {
        let (utc, ..) = clock::instant();
        let on = self.settings.borrow().weather;
        let auto = self.settings.borrow().city.is_none();
        let found = store::weather(&self.weather_key())
            .filter(|(at, _)| on && (0..MAX_AGE_MS).contains(&(utc - at)))
            .map(|(at, mut w)| {
                // 按电脑位置自动定位的，连区县一起显示；选定城市的只显示城市
                if auto && w.precise && !w.district.is_empty() && w.district != w.city {
                    w.city = format!("{} {}", w.city, w.district);
                }
                (at, w)
            });
        self.weather_at.set(found.as_ref().map(|f| f.0));
        self.status.borrow_mut().weather = found.map(|f| f.1);
        self.update_bar_weather();
    }

    /// 任务栏时钟的第二行：日期、农历或天气（没有天气时显示日期）
    fn update_bar_weather(&self) {
        let line = self.settings.borrow().clock_line;
        let shown = line == ClockLine::Weather;
        let status = self.status.borrow();
        let lines = match status.weather.as_ref().filter(|_| shown) {
            Some(w) => vec![format!("{} {}°", w.text, w.temp), format!("{}°", w.temp)],
            None => Vec::new(),
        };
        if let Some(b) = self.bar.borrow().as_ref() {
            b.set_lunar(line == ClockLine::Lunar);
            b.set_weather(lines);
        }
    }

    /// 任务栏上显示天气时，下一次更新的时刻；不显示就不在后台联网
    fn hourly_weather(&self, utc: i64) -> Option<i64> {
        let s = self.settings.borrow();
        let shown = s.weather && s.clock_line == ClockLine::Weather && self.bar.borrow().is_some();
        let free = self.forecaster.handle().is_none() && store::api_base().is_some();
        let next = || self.weather_plan.borrow().next_hourly(utc, self.weather_at.get());
        (shown && free).then(next)
    }

    fn start_weather(&self) {
        self.weather_plan.borrow_mut().tried(clock::instant().0);
        self.forecaster.start(&format!("{} {}", net::WEATHER_ARG, self.weather_key()));
    }

    /// 打开了日历：数据不够新就更新，先显示手里的
    fn weather_on_open(&self) {
        let (utc, ..) = clock::instant();
        // 用户可能刚在系统设置里打开了定位：马上按位置重新查
        let allowed = location::allowed();
        let was = std::mem::replace(&mut self.status.borrow_mut().location_allowed, allowed);
        if allowed && !was && self.settings.borrow().city.is_none() {
            self.weather_plan.borrow_mut().reset();
            self.weather_at.set(None);
        }
        let on = self.settings.borrow().weather && store::api_base().is_some();
        let wanted = self.weather_plan.borrow().wanted_on_open(utc, self.weather_at.get());
        if on && wanted && self.forecaster.handle().is_none() {
            self.start_weather();
        }
    }

    fn weather_done(&self) {
        self.load_weather();
        self.arm();
        self.popup.set_prefs(&self.holidays(), self.prefs());
        forecast::update(self.prefs(), self.today.get());
    }

    fn show_forecast(&self) {
        forecast::show(self.hwnd, self.prefs(), self.today.get());
    }

    /// 定到下一个零点、下一次报时、下一次联网，取最早的
    fn arm(&self) {
        let (utc, _, now) = clock::instant();
        let rules = self.settings.borrow().chime.clone();
        let chime = self.scheduler.borrow_mut().arm(utc, now, rules.enabled, rules.half_hour);
        // 正在联网时不用定，结束了自然会再约
        let fetch = self.fetcher.handle().is_none().then(|| self.plan.borrow().due());
        let weather = self.hourly_weather(utc);
        let due = [chime, fetch, weather].into_iter().flatten().filter(|d| *d != i64::MAX).min();
        self.timer.arm_for(self.today.get(), due);
    }

    fn chime(&self, slot: Slot) {
        let rules = self.settings.borrow().chime.clone();
        let context = Context {
            workday: self.holidays().is_workday(slot.date),
            fullscreen: fullscreen(),
            locked: locked(),
        };
        if rules.allows(slot, context) {
            let Slot { hour, minute, .. } = slot;
            let (sound, volume) = (rules.sound, rules.volume);
            self.player.start(&Request { sound, hour, minute, volume }.to_args());
            // 全屏游戏、视频上面弹窗会打断它，没设"全屏时静音"也不弹
            if rules.popup && !context.fullscreen && !context.locked {
                announce::show(hour, minute);
            }
        }
    }

    /// 试听当前小时的报时。布谷鸟最多叫十二声，试听只叫两声
    fn preview(&self) {
        let rules = self.settings.borrow().chime.clone();
        let hour = if rules.sound == Sound::Cuckoo { 2 } else { clock::local_now().1.hour };
        let (sound, volume) = (rules.sound, rules.volume);
        self.player.start(&Request { sound, hour, minute: 0, volume }.to_args());
    }

    /// 点了"试听"：连同屏幕中间的时间一起看
    fn try_out(&self) {
        self.preview();
        if self.settings.borrow().chime.popup {
            self.show_card();
        }
    }

    fn show_card(&self) {
        announce::show(clock::local_now().1.hour, 0);
    }

    fn start_fetch(&self, asked: bool) {
        self.asked.set(asked);
        let year = self.today.get().year;
        if !self.fetcher.start(&format!("{} {year}", net::ARG)) {
            self.fetch_done(false);
        }
    }

    fn fetch_done(&self, ok: bool) {
        let (utc, ..) = clock::instant();
        self.plan.borrow_mut().finished(utc, ok, random());
        if ok {
            store::set_last_fetch(utc);
        }
        // 部分成功也有用：拿到的都已校验并存好
        self.holidays.replace(Rc::new(store::holidays(self.today.get().year)));
        let asked = self.asked.replace(false);
        let update = match (store::newer_release(), ok, asked) {
            (Some(r), _, _) => Update::Available(r.version),
            (None, true, true) => Update::Latest,
            (None, false, true) => Update::Failed,
            _ => Update::Unknown,
        };
        self.status.borrow_mut().update = update;
        self.arm();
        self.popup.set_prefs(&self.holidays(), self.prefs());
    }

    /// 执行设置页、引导页上的动作
    fn act(&self, act: Act) {
        match act {
            Act::Change(c) => self.change(c),
            Act::Autostart(on) => {
                autostart::set(on);
                self.status.borrow_mut().autostart = autostart::enabled();
            }
            Act::Preview => self.try_out(),
            Act::CheckUpdate => {
                if store::api_base().is_none() {
                    self.status.borrow_mut().update = Update::Failed;
                } else {
                    self.status.borrow_mut().update = Update::Checking;
                    self.start_fetch(true);
                    self.arm();
                }
            }
            Act::OpenUpdate => open::start("update"),
            Act::TaskbarSettings => open::start("taskbar"),
            Act::LocationSettings => open::start("location"),
            Act::ShowForecast => {
                self.popup.hide();
                self.show_forecast();
                // 数据旧了顺便更新，回来后窗口跟着换
                self.weather_on_open();
            }
            Act::Welcomed | Act::CaptureHotkey | Act::OpenProvince(_) => {}
        }
        self.popup.set_prefs(&self.holidays(), self.prefs());
        // 未来天气窗口的设置页也要跟着变（在那里改的、在日历里改的都一样）
        forecast::update(self.prefs(), self.today.get());
    }

    /// 改一项设置并存盘，让它立刻生效
    fn change(&self, change: Change) {
        self.settings.borrow_mut().apply(change);
        store::save(&self.settings.borrow());
        match change {
            // 换声音、调音量后马上听到效果；关掉报时就别再响
            Change::Sound(_) | Change::Volume(_) => self.preview(),
            Change::Chime(false) => self.player.stop(),
            // 打开时让用户看一眼是什么样
            Change::ChimePopup(true) => self.show_card(),
            Change::ChimePopup(false) => announce::close(),
            Change::Hotkey(h) => {
                self.status.borrow_mut().hotkey_failed = !hotkey::register(self.hwnd, h);
            }
            Change::PlainIcon(_) => self.redraw(),
            Change::Skin(k) => {
                look::set_skin(k);
                self.redraw();
            }
            Change::ReplaceClock(_) => self.sync_bar(),
            Change::Hour24(on) => {
                if let Some(b) = self.bar.borrow().as_ref() {
                    b.set_hour24(on);
                }
            }
            Change::Weather(_) | Change::City(_) | Change::ClockLine(_) => {
                // 正在取的可能是旧城市的，不要了
                self.forecaster.stop();
                self.weather_plan.borrow_mut().reset();
                self.load_weather();
                self.weather_on_open();
            }
            _ => {}
        }
        self.arm();
        // 右键菜单里改的（比如关掉天气）也让开着的预报窗口知道
        forecast::update(self.prefs(), self.today.get());
    }

    fn show_menu(&self) {
        let Some(command) = menu::show(self.hwnd, &self.prefs()) else { return };
        match command {
            Command::Open => self.open(Page::Days),
            Command::Settings => self.open(Page::Settings),
            Command::Change(c) => self.change(c),
            Command::Preview => self.try_out(),
            Command::DateTime => open::start("datetime"),
            Command::Update => open::start("update"),
            // SAFETY: hwnd 属于当前线程。
            Command::Exit => _ = unsafe { DestroyWindow(self.hwnd) },
        }
    }

    /// 按设置挂上或撤下任务栏时钟。有时钟就收起托盘图标，没有就放回来，
    /// 两个入口任何时候都至少有一个。
    fn sync_bar(&self) {
        let wanted = self.settings.borrow().replace_clock && store::may_replace_clock();
        let attached = self.bar.borrow().is_some();
        if wanted && !attached {
            let bar = TaskbarClock::start(self.hwnd, self.settings.borrow().hour24);
            self.bar.replace(bar);
        } else if !wanted && attached {
            self.bar.replace(None);
        }
        if self.bar.borrow().is_some() {
            self.tray.hide();
            self.update_bar_weather();
        } else {
            self.tray.add();
        }
    }

    fn refresh_bar(&self) {
        if let Some(b) = self.bar.borrow().as_ref() {
            b.refresh();
        }
    }

    /// 弹窗贴着谁：任务栏时钟，没有就是托盘图标
    fn anchor(&self) -> IRect {
        let bar = self.bar.borrow().as_ref().and_then(TaskbarClock::rect);
        bar.unwrap_or_else(|| self.tray.rect())
    }

    fn on_clock(&self, event: usize) {
        match event {
            taskbar::DOWN => self.popup.tray_mouse_down(),
            taskbar::UP => self.click(),
            taskbar::MENU => {
                self.popup.hide();
                self.show_menu();
            }
            // 资源管理器重启：先放回托盘图标，任务栏就绪后会广播 TaskbarCreated，再挂一次。
            // 自己撤下的那次，bar 里已经是空的或者新的，不受影响
            taskbar::GONE => {
                let dead = self.bar.borrow().as_ref().is_some_and(|b| b.rect().is_none());
                if dead {
                    self.bar.replace(None);
                    self.tray.add();
                }
            }
            _ => {}
        }
    }

    /// 点了任务栏时钟或托盘图标
    fn click(&self) {
        self.popup.tray_click(self.anchor(), &self.holidays(), self.prefs());
        if self.popup.is_visible() {
            self.weather_on_open();
        }
    }

    fn open(&self, page: Page) {
        if !self.popup.is_visible() {
            // 在任务管理器里可能改过，每次打开都重新看
            self.status.borrow_mut().autostart = autostart::enabled();
            self.popup.show(self.anchor(), &self.holidays(), self.prefs(), page);
            self.weather_on_open();
        }
    }

    fn on_hotkey(&self) {
        if self.popup.capturing() {
            // 正在改快捷键时按了现有的：等于选它自己
            let current = self.settings.borrow().hotkey;
            if let Some(h) = current {
                let act = self.popup.input(&self.holidays(), |v| v.captured(h));
                act.into_iter().for_each(|a| self.act(a));
            }
        } else if self.popup.is_visible() {
            self.popup.hide();
        } else {
            self.open(Page::Days);
        }
    }

    /// 首次运行的引导。弹出就算看过，不会再弹第二次
    fn welcome(&self) {
        self.settings.borrow_mut().welcomed = true;
        store::save(&self.settings.borrow());
        self.open(Page::Welcome);
    }

    fn redraw(&self) {
        self.tray.refresh(self.today.get(), self.settings.borrow().plain_icon);
        self.popup.refresh(&self.holidays());
        self.refresh_bar();
        // 过了零点"今天"要往后挪；系统换了深浅色也要跟着变
        forecast::update(self.prefs(), self.today.get());
        forecast::refresh();
    }
}

/// 同一个设置目录已有实例在运行：请它弹出日历
unsafe fn show_existing(title: &str) {
    let hwnd = FindWindowW(wide(CLASS).as_ptr(), wide(title).as_ptr());
    if !hwnd.is_null() {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        // 把抢前台的权利让给它，否则弹出来没有焦点
        AllowSetForegroundWindow(pid);
        PostMessageW(hwnd, WM_SHOW, 0, 0);
    }
}

/// 运行到用户退出，返回进程退出码。
pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = helper::dispatch(&args) {
        return code;
    }
    let at_boot = args.iter().any(|a| a == autostart::ARG);
    // SAFETY: 全部是主线程上的常规 Win32 调用，指针在调用期间有效。
    unsafe {
        let title = format!("{}{}", qd_core::APP_NAME, store::instance_suffix());
        let name = format!("Local\\QingDian.Calendar{}", store::instance_suffix());
        let mutex = CreateMutexW(null(), 0, wide(&name).as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            if !at_boot {
                show_existing(&title);
            }
            return 0;
        }

        let hinst = GetModuleHandleW(null());
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return 1;
        }

        WM_TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));

        // 必须是普通的顶层窗口：HWND_MESSAGE 窗口收不到 TaskbarCreated 等广播
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide(&title).as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return 1;
        }
        // 毛玻璃还没有在 Win11 真机上验证，先用启动参数打开
        let glass = args.iter().any(|a| a == "--glass");
        // 皮肤要在建窗口之前定下来
        let settings = store::load();
        look::set_skin(settings.skin);
        let (Some(popup), Some(timer)) = (Popup::new(Some(popup_proc), glass), Timer::new()) else {
            return 1;
        };

        let today = clock::today();
        autostart::repair();
        let plan = match store::api_base() {
            Some(_) => Plan::at_start(clock::instant().0, store::last_fetch(), random()),
            None => Plan::never(),
        };
        let status = Status {
            version: store::VERSION,
            has_voice: has_chinese_voice(),
            autostart: autostart::enabled(),
            clock_supported: taskbar::supported(),
            hotkey_failed: !hotkey::register(hwnd, settings.hotkey),
            weather: None,
            location_allowed: location::allowed(),
            update: store::newer_release()
                .map_or(Update::Unknown, |r| Update::Available(r.version)),
        };
        // 开机自动启动的不弹引导，等用户下次自己打开
        let welcome = !settings.welcomed && !at_boot;
        let app = Rc::new(App {
            hwnd,
            tray: Tray::new(hwnd, today, settings.plain_icon),
            bar: RefCell::new(None),
            popup,
            timer,
            today: Cell::new(today),
            holidays: RefCell::new(Rc::new(store::holidays(today.year))),
            settings: RefCell::new(settings),
            status: RefCell::new(status),
            scheduler: RefCell::default(),
            player: Helper::new(),
            fetcher: Helper::new(),
            plan: RefCell::new(plan),
            asked: Cell::new(false),
            forecaster: Helper::new(),
            weather_plan: RefCell::default(),
            weather_at: Cell::new(None),
        });
        app.load_weather();
        app.sync_bar();
        app.arm();
        if welcome {
            SetTimer(hwnd, TIMER_WELCOME, 600, None);
        }
        APP.set(Some(app.clone()));

        let code = message_loop(&app);
        CloseHandle(mutex);
        code
    }
}

unsafe fn message_loop(app: &App) -> i32 {
    let mut msg: MSG = zeroed();
    loop {
        // 定时器，加上正在运行的联网子进程
        let mut handles: [HANDLE; 3] = [app.timer.handle(), null_mut(), null_mut()];
        let mut count = 1;
        for h in [&app.fetcher, &app.forecaster].into_iter().filter_map(Helper::handle) {
            handles[count as usize] = h;
            count += 1;
        }
        let r = MsgWaitForMultipleObjectsEx(
            count,
            handles.as_ptr(),
            INFINITE,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
        if r == WAIT_FAILED {
            return 1;
        }
        if r == WAIT_OBJECT_0 {
            app.on_wake();
        }
        if let Some(code) = app.fetcher.finished() {
            app.fetch_done(code == 0);
        }
        if app.forecaster.finished().is_some() {
            app.weather_done();
        }
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return msg.wParam as i32;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        // 托盘图标要在窗口还在时删除
        if let Some(a) = APP.take() {
            a.popup.hide();
            announce::close();
            forecast::close();
            a.bar.replace(None);
            a.tray.remove();
            a.player.stop();
            a.fetcher.stop();
            a.forecaster.stop();
        }
        PostQuitMessage(0);
        return 0;
    }
    let Some(app) = app() else { return DefWindowProcW(hwnd, msg, wp, lp) };
    match msg {
        // NOTIFYICON_VERSION_4：事件在 lParam 低 16 位
        WM_TRAY => match lp as u32 & 0xFFFF {
            WM_LBUTTONDOWN => app.popup.tray_mouse_down(),
            WM_LBUTTONDBLCLK => app.popup.tray_double_click(),
            NIN_SELECT => app.click(),
            // 键盘选中：按回车系统会连发两次，所以只开不关
            NIN_KEYSELECT => app.open(Page::Days),
            WM_CONTEXTMENU => {
                app.popup.hide();
                app.show_menu();
            }
            _ => {}
        },
        WM_SHOW => app.open(Page::Days),
        WM_FORECAST_ACT => forecast::take_acts().into_iter().for_each(|a| app.act(a)),
        WM_HOTKEY => app.on_hotkey(),
        WM_TIMER if wp == TIMER_WELCOME => {
            KillTimer(hwnd, TIMER_WELCOME);
            app.welcome();
        }
        WM_CLOCK => app.on_clock(wp),
        WM_TIMECHANGE => {
            app.on_wake();
            app.refresh_bar();
        }
        WM_POWERBROADCAST => {
            if wp as u32 == PBT_APMRESUMEAUTOMATIC {
                app.on_wake();
                app.refresh_bar();
            }
            return 1;
        }
        // 任务栏主题、缩放、主屏幕变化都会影响图标。这些消息不频繁，直接重画
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => app.redraw(),
        m if m != 0 && m == WM_TASKBAR_CREATED.get() => {
            app.redraw();
            app.sync_bar();
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(app) = app().filter(|a| a.popup.hwnd() == hwnd) else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let (popup, holidays) = (&app.popup, &*app.holidays());
    // 坐标是有符号的：多屏时可能为负
    let point = || popup.point(i32::from(lp as i16), i32::from((lp >> 16) as i16));
    let act = match msg {
        WM_LBUTTONDOWN => {
            let p = point();
            popup.input(holidays, |v| v.mouse_down(p))
        }
        WM_LBUTTONUP => {
            let p = point();
            popup.input(holidays, |v| v.mouse_up(p))
        }
        WM_MOUSEWHEEL => {
            let notches = f32::from((wp >> 16) as i16) / WHEEL_DELTA;
            popup.input(holidays, |v| v.mouse_wheel(notches))
        }
        // 等待新的快捷键：带 Alt 的组合走 WM_SYSKEYDOWN
        WM_KEYDOWN | WM_SYSKEYDOWN if popup.capturing() && wp as u16 != VK_ESCAPE => {
            hotkey::from_key(wp as u16).and_then(|h| popup.input(holidays, |v| v.captured(h)))
        }
        WM_KEYDOWN => match key(wp as u16) {
            Some(k) => popup.input(holidays, |v| v.key(k)),
            None => return DefWindowProcW(hwnd, msg, wp, lp),
        },
        _ => return popup_other(&app, hwnd, msg, wp, lp),
    };
    if let Some(act) = act {
        app.act(act);
    }
    0
}

unsafe fn popup_other(app: &App, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (popup, holidays) = (&app.popup, &*app.holidays());
    match msg {
        WM_PAINT => popup.on_paint(),
        WM_ERASEBKGND => return 1,
        WM_TIMER => popup.tick(holidays),
        WM_MOUSEMOVE => {
            let p = popup.point(i32::from(lp as i16), i32::from((lp >> 16) as i16));
            popup.mouse_move(holidays, p);
        }
        WM_MOUSELEAVE => popup.mouse_leave(holidays),
        WM_ACTIVATE if wp as u32 & 0xFFFF == WA_INACTIVE => popup.focus_lost(),
        // Alt+F4 只关弹窗，不销毁窗口
        WM_CLOSE => popup.hide(),
        // 显示前已按目标屏幕的缩放算好大小，不接受系统建议的尺寸
        WM_DPICHANGED => {}
        // 显示期间分辨率或缩放变了，位置已不准，关掉让用户重新打开
        WM_DISPLAYCHANGE => popup.hide(),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
fn key(vk: u16) -> Option<Key> {
    Some(match vk {
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_HOME => Key::Home,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_TAB => Key::Tab,
        VK_ESCAPE => Key::Escape,
        _ => return None,
    })
}
