//! 替换任务栏右下角的系统时钟（Win10）。
//!
//! 我们的窗口是系统时钟 TrayClockWClass 的子窗口，铺满它：子窗口永远在父窗口上面，
//! 跟着任务栏移动、自动隐藏、被全屏程序遮住，都由系统负责。（做成兄弟窗口不行：
//! 托盘图标闪烁时资源管理器每秒都会把系统时钟提到最前。）
//!
//! 系统时钟原本没有 WS_CLIPCHILDREN，重画时会盖掉子窗口，所以给它补上这个标志，退出时还原。
//! 没有子窗口时这个标志不起作用，所以就算我们崩溃没来得及还原，系统时钟也照常显示。
//!
//! 跨进程的父子窗口会共享输入队列：这个窗口所在的线程卡住，任务栏也会卡住。
//! 所以它单独一个线程，只做画字和转发点击，绝不做耗时的事。

use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qd_ui::bar::{backdrop, paint_bar, Bar};
use qd_ui::placement::IRect;
use qd_ui::Rect;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Globalization::{
    GetLocaleInfoEx, GetTimeFormatEx, LOCALE_SSHORTTIME, TIME_NOSECONDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, GetTextExtentPoint32W, InvalidateRect, RedrawWindow,
    SelectObject, ANTIALIASED_QUALITY, HDC, PAINTSTRUCT, RDW_ERASE, RDW_INVALIDATE,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
    GetClientRect, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect, IsWindow,
    IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
    SetTimer, SetWindowLongPtrW, SetWindowPos, TranslateMessage, GWL_STYLE, GW_CHILD, IDC_ARROW,
    MA_NOACTIVATE, MSG, SWP_NOACTIVATE, SWP_NOZORDER, WM_APP, WM_DESTROY, WM_ERASEBKGND,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOPARENTNOTIFY,
    WS_VISIBLE,
};

use crate::clock;
use crate::look::windows_build;
use crate::render_gdi::{create_font, draw_translucent, Dib};
use crate::util::{light_taskbar, wide};

/// 发给主窗口的消息，wParam 是下面的事件
pub const WM_CLOCK: u32 = WM_APP + 3;
pub const DOWN: usize = 1;
pub const UP: usize = 2;
pub const MENU: usize = 3;
/// 窗口没了：自己退出，或资源管理器重启把它一起销毁了
pub const GONE: usize = 4;

/// 主线程发给时钟窗口的消息
const WM_REFRESH: u32 = WM_APP + 1;
const WM_QUIT_CLOCK: u32 = WM_APP + 2;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_MINUTE: usize = 1;
const TIMER_FIT: usize = 2;
const BUILD_WIN11: u32 = 22_000;

/// 主线程手里的遥控器
pub struct TaskbarClock {
    hwnd: Arc<AtomicIsize>,
    /// 线程结束时另一头会断开
    done: Receiver<()>,
    weather: Arc<Mutex<Vec<String>>>,
    hour24: Arc<AtomicBool>,
    lunar: Arc<AtomicBool>,
}

/// Win11 的时钟不是独立窗口，没法这样替换
fn find_system_clock() -> Option<HWND> {
    if windows_build() >= BUILD_WIN11 {
        return None;
    }
    // SAFETY: 类名以 0 结尾。
    unsafe {
        let child =
            |p: HWND, class: &str| FindWindowExW(p, null_mut(), wide(class).as_ptr(), null());
        let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        let tray =
            (!bar.is_null()).then(|| child(bar, "TrayNotifyWnd")).filter(|h| !h.is_null())?;
        let clock = child(tray, "TrayClockWClass");
        let mut r: RECT = zeroed();
        // 用户在系统设置里关掉了时钟：没有地方可放
        let usable = !clock.is_null()
            && IsWindowVisible(clock) != 0
            && GetWindowRect(clock, &mut r) != 0
            && r.right > r.left
            && r.bottom > r.top;
        usable.then_some(clock)
    }
}

/// 这台电脑能不能替换
pub fn supported() -> bool {
    windows_build() < BUILD_WIN11
}

impl TaskbarClock {
    /// 启动时钟线程。当前没有可替换的系统时钟时返回 None
    /// hour24：用 24 小时制，否则 12 小时制
    pub fn start(owner: HWND, hour24: bool) -> Option<TaskbarClock> {
        Self::start_on(owner, find_system_clock()?, hour24)
    }

    /// 挂到指定的时钟窗口上
    fn start_on(owner: HWND, clock: HWND, hour24: bool) -> Option<TaskbarClock> {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let shared = hwnd.clone();
        // 句柄只是编号，可以跨线程传
        let (owner, clock) = (owner as isize, clock as isize);
        let weather = Arc::new(Mutex::new(Vec::new()));
        let hour24 = Arc::new(AtomicBool::new(hour24));
        let lunar = Arc::new(AtomicBool::new(false));
        let shared_view =
            Shared { weather: weather.clone(), hour24: hour24.clone(), lunar: lunar.clone() };
        let (ready, wait) = channel();
        let (alive, done) = channel::<()>();
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                run(owner as HWND, clock as HWND, &shared, shared_view, &ready);
                drop(alive);
            })
            .ok()?;
        // 等窗口建好再返回，主线程才知道要不要保留托盘图标。
        // 资源管理器卡住时建窗口会一直等它，不能让主程序也跟着卡死
        wait.recv_timeout(Duration::from_secs(2)).unwrap_or(false).then_some(TaskbarClock {
            hwnd,
            done,
            weather,
            hour24,
            lunar,
        })
    }

    /// 第二行显示农历，否则显示日期（有天气时显示天气）
    pub fn set_lunar(&self, on: bool) {
        if self.lunar.swap(on, Ordering::AcqRel) != on {
            self.refresh();
        }
    }

    /// 改成 24 小时制或 12 小时制
    pub fn set_hour24(&self, on: bool) {
        if self.hour24.swap(on, Ordering::AcqRel) != on {
            self.refresh();
        }
    }

    fn handle(&self) -> HWND {
        self.hwnd.load(Ordering::Acquire) as HWND
    }

    fn post(&self, msg: u32) {
        let h = self.handle();
        if !h.is_null() {
            // SAFETY: 窗口可能刚被销毁，投递失败无妨。
            unsafe { PostMessageW(h, msg, 0, 0) };
        }
    }

    /// 时间、日期或外观变了
    pub fn refresh(&self) {
        self.post(WM_REFRESH);
    }

    /// 第二行要显示的天气，从详到略；空的显示日期或农历
    pub fn set_weather(&self, lines: Vec<String>) {
        let mut current = self.weather.lock().unwrap_or_else(|e| e.into_inner());
        if *current != lines {
            *current = lines;
            drop(current);
            self.refresh();
        }
    }

    pub fn rect(&self) -> Option<IRect> {
        let mut r: RECT = unsafe { zeroed() };
        // SAFETY: 窗口失效时返回 0。
        let ok = unsafe { GetWindowRect(self.handle(), &mut r) != 0 };
        ok.then_some(IRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
    }
}

impl Drop for TaskbarClock {
    fn drop(&mut self) {
        self.post(WM_QUIT_CLOCK);
        // 等它收完尾再走，否则进程先结束，系统时钟的标志就还原不了。
        // 时钟线程不会反过来等主线程，所以不会互相卡住；保险起见最多等一秒
        let _ = self.done.recv_timeout(Duration::from_secs(1));
    }
}

/// 主线程可以随时改的显示内容
struct Shared {
    weather: Arc<Mutex<Vec<String>>>,
    hour24: Arc<AtomicBool>,
    lunar: Arc<AtomicBool>,
}

/// 时钟线程自己的状态
struct State {
    owner: HWND,
    hwnd: HWND,
    clock: HWND,
    /// 和系统时钟一样大
    size: (i32, i32),
    hover: bool,
    shared: Shared,
    dib: Option<Dib>,
    shown: String,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// 借用只在闭包期间存在，闭包里不要调用会发消息的系统函数
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

unsafe fn size_of_clock(clock: HWND) -> Option<(i32, i32)> {
    let mut r: RECT = zeroed();
    (GetClientRect(clock, &mut r) != 0 && r.right > 0 && r.bottom > 0)
        .then_some((r.right, r.bottom))
}

fn run(owner: HWND, clock: HWND, hwnd_out: &AtomicIsize, shared: Shared, ready: &Sender<bool>) {
    // SAFETY: 窗口属于本线程，线程结束前清理。
    unsafe {
        set_clip_children(clock, true);
        // 系统时钟原本没有子窗口，也没有这个标志。只要没有别的子窗口就清掉，
        // 不看"原来有没有"：上次崩溃可能留下了它
        let restore = || {
            if IsWindow(clock) != 0 && GetWindow(clock, GW_CHILD).is_null() {
                set_clip_children(clock, false);
            }
        };
        let created = size_of_clock(clock).map(|size| (create(clock, size), size));
        let Some((hwnd, size)) = created.filter(|c| !c.0.is_null()) else {
            restore();
            let _ = ready.send(false);
            return;
        };
        let dib = None;
        STATE.set(Some(State {
            owner,
            hwnd,
            clock,
            size,
            hover: false,
            shared,
            dib,
            shown: String::new(),
        }));
        refresh(true);
        arm_minute(hwnd);
        hwnd_out.store(hwnd as isize, Ordering::Release);
        if ready.send(true).is_err() {
            // 主线程等不及，已经放弃了，自己撤掉
            DestroyWindow(hwnd);
        }

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        hwnd_out.store(0, Ordering::Release);
        STATE.set(None);
        restore();
        // 让系统时钟马上重画，不等下一分钟
        if IsWindow(clock) != 0 {
            RedrawWindow(clock, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE);
        }
        PostMessageW(owner, WM_CLOCK, GONE, 0);
    }
}

unsafe fn create(clock: HWND, (w, h): (i32, i32)) -> HWND {
    let class = wide("QingDian.Calendar.Clock");
    let mut wc: WNDCLASSW = zeroed();
    wc.lpfnWndProc = Some(wnd_proc);
    wc.hInstance = GetModuleHandleW(null());
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.lpszClassName = class.as_ptr();
    // 资源管理器重启后会再注册一次，失败无妨
    RegisterClassW(&wc);
    CreateWindowExW(
        WS_EX_NOPARENTNOTIFY,
        class.as_ptr(),
        wide(qd_core::APP_NAME).as_ptr(),
        WS_CHILD | WS_VISIBLE,
        0,
        0,
        w,
        h,
        clock,
        null_mut(),
        wc.hInstance,
        null(),
    )
}
/// 系统时钟的大小变了（时间变长变短、任务栏改高度、换缩放），跟着变
fn fit() {
    let Some((me, clock, old)) = with(|s| (s.hwnd, s.clock, s.size)) else { return };
    // SAFETY: 窗口都有效；SetWindowPos 会同步发消息，此时没有借用状态。
    unsafe {
        if let Some(size) = size_of_clock(clock).filter(|s| *s != old) {
            with(|s| s.size = size);
            let flags = SWP_NOACTIVATE | SWP_NOZORDER;
            SetWindowPos(me, null_mut(), 0, 0, size.0, size.1, flags);
            refresh(true);
        }
    }
}

/// 给系统时钟加上或去掉"绘制时避开子窗口"
unsafe fn set_clip_children(clock: HWND, on: bool) {
    let style = GetWindowLongPtrW(clock, GWL_STYLE);
    let bit = WS_CLIPCHILDREN as isize;
    if (style & bit != 0) != on {
        SetWindowLongPtrW(clock, GWL_STYLE, if on { style | bit } else { style & !bit });
    }
}

/// 24 小时制是 16:05、03:03（和系统时钟一样补零）；12 小时制尽量照用户在系统里设的格式，系统本身是 24 小时制时
/// 才自己拼一个，上午下午的位置按语言习惯：中文在前，英文在后
fn time_text(hour24: bool) -> String {
    let c = clock::local_now().1;
    let plain = || format!("{:02}:{:02}", c.hour, c.minute);
    if hour24 {
        return plain();
    }
    let system = locale_text(LOCALE_SSHORTTIME).unwrap_or_default();
    let designator = format_time(Some("tt")).unwrap_or_default();
    let pattern = twelve_hour_pattern(&system, &designator);
    format_time(Some(&pattern)).map_or_else(plain, |t| t.trim().to_string())
}

/// 系统是 12 小时制就用系统的，否则拼一个
fn twelve_hour_pattern(system: &str, designator: &str) -> String {
    if system.contains('h') {
        system.to_string()
    } else if designator.is_ascii() {
        "h:mm tt".to_string()
    } else {
        "tt h:mm".to_string()
    }
}

/// 按格式写出现在的时间；None 是系统格式（不带秒）
fn format_time(pattern: Option<&str>) -> Option<String> {
    let mut buffer = [0u16; 40];
    let pattern = pattern.map(wide);
    let (flags, format) = match &pattern {
        Some(p) => (0, p.as_ptr()),
        None => (TIME_NOSECONDS, null()),
    };
    // SAFETY: 缓冲区长度如实传入；空指针表示当前用户的语言、当前时间。
    let n = unsafe {
        GetTimeFormatEx(null(), flags, null(), format, buffer.as_mut_ptr(), buffer.len() as i32)
    };
    let n = (n.max(1) - 1) as usize;
    (n > 0).then(|| String::from_utf16_lossy(&buffer[..n]))
}

fn locale_text(kind: u32) -> Option<String> {
    let mut buffer = [0u16; 80];
    // SAFETY: 缓冲区长度如实传入；空指针表示当前用户的语言。
    let n = unsafe { GetLocaleInfoEx(null(), kind, buffer.as_mut_ptr(), buffer.len() as i32) };
    let n = (n.max(1) - 1) as usize;
    (n > 0).then(|| String::from_utf16_lossy(&buffer[..n]))
}

/// 文字的实际宽度，逻辑像素
fn measure(dc: HDC, text: &str, size: f32, scale: f32) -> f32 {
    let chars: Vec<u16> = text.encode_utf16().collect();
    let mut s: SIZE = unsafe { zeroed() };
    // SAFETY: dc 有效；字体用完换回并删除。
    unsafe {
        let font = create_font((size * scale).round() as i32, false, ANTIALIASED_QUALITY.into());
        let old = SelectObject(dc, font);
        GetTextExtentPoint32W(dc, chars.as_ptr(), chars.len() as i32, &mut s);
        SelectObject(dc, old);
        DeleteObject(font);
    }
    s.cx as f32 / scale
}

/// 重新画一遍。内容没变且不是强制的就什么都不做
fn refresh(force: bool) {
    let hour24 = with(|s| s.shared.hour24.load(Ordering::Acquire)).unwrap_or(true);
    let (time, today, light) = (time_text(hour24), clock::today(), light_taskbar());
    let hwnd = with(|s| {
        // 主线程只在改文字的一瞬间持有这把锁，不会让任务栏等
        let weather = s.shared.weather.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let lunar = s.shared.lunar.load(Ordering::Acquire);
        let key = format!("{time}|{today:?}|{light}|{}|{lunar}|{weather:?}", s.hover);
        if !force && s.shown == key {
            return null_mut();
        }
        let (w, h) = s.size;
        // SAFETY: hwnd 有效。
        let scale = unsafe { GetDpiForWindow(s.hwnd) }.max(96) as f32 / 96.0;
        let Some(mut dib) = Dib::new(w, h) else { return null_mut() };
        let size = (w as f32 / scale, h as f32 / scale);
        let hover = s.hover;
        let bar = Bar { size, time: &time, today, light, hover, lunar, weather: &weather };
        let list = paint_bar(&bar, |t, size| measure(dib.dc, t, size, scale));
        let full = Rect::new(0.0, 0.0, size.0 + 1.0, size.1 + 1.0);
        draw_translucent(&mut dib, &list, scale, full, backdrop(s.hover));
        s.dib = Some(dib);
        s.shown = key;
        s.hwnd
    });
    if let Some(h) = hwnd.filter(|h| !h.is_null()) {
        // SAFETY: hwnd 有效。
        unsafe { InvalidateRect(h, null(), 0) };
    }
}

/// 对齐到下一分钟，每分钟只醒一次
fn arm_minute(hwnd: HWND) {
    let (_, c, to_next_second) = clock::local_now();
    let ms = (59 - c.second.min(59)) * 1000 + to_next_second;
    // SAFETY: hwnd 有效；同一编号会替换原来的定时器。
    unsafe { SetTimer(hwnd, TIMER_MINUTE, ms, None) };
}

fn set_hover(on: bool) {
    if with(|s| std::mem::replace(&mut s.hover, on) != on) == Some(true) {
        refresh(true);
    }
}

fn tell(event: usize) {
    if let Some(owner) = with(|s| s.owner) {
        // SAFETY: 主窗口与本线程同进程。
        unsafe { PostMessageW(owner, WM_CLOCK, event, 0) };
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            // 透明度直接写进任务栏的画面，平时透明处露出任务栏底色
            with(|s| {
                if let Some(d) = &s.dib {
                    d.blit_to(dc);
                }
            });
            EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == TIMER_FIT => {
            KillTimer(hwnd, TIMER_FIT);
            fit();
        }
        WM_TIMER => {
            arm_minute(hwnd);
            refresh(false);
            // 系统时钟在整分重排自己的宽度，等它排完再对齐
            SetTimer(hwnd, TIMER_FIT, 1500, None);
        }
        WM_REFRESH => {
            arm_minute(hwnd);
            refresh(true);
            fit();
            SetTimer(hwnd, TIMER_FIT, 1500, None);
        }
        // 点时钟不抢焦点，弹窗才能自己判断是开还是关
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => tell(DOWN),
        WM_LBUTTONUP => tell(UP),
        WM_RBUTTONUP => tell(MENU),
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut t);
            set_hover(true);
        }
        WM_MOUSELEAVE => set_hover(false),
        WM_QUIT_CLOCK => {
            DestroyWindow(hwnd);
        }
        WM_DESTROY => PostQuitMessage(0),
        // 资源管理器崩溃时可能收不到 WM_DESTROY
        WM_NCDESTROY => {
            PostQuitMessage(0);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_clock_formats_give_a_time() {
        let t24 = time_text(true);
        let h: u32 = t24.split(':').next().unwrap().parse().unwrap();
        assert!(h < 24 && t24.len() <= 5, "{t24}");
        let t12 = time_text(false);
        assert!(t12.chars().any(|c| c.is_ascii_digit()) && t12.chars().count() <= 20, "{t12}");
        // 12 小时制的钟点不会超过 12
        let digits: String =
            t12.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| *c != ':').collect();
        assert!((1..=12).contains(&digits.parse::<u32>().unwrap()), "{t12}");
    }

    #[test]
    fn twelve_hour_pattern_follows_the_language() {
        // 系统已经是 12 小时制：照用
        assert_eq!(twelve_hour_pattern("h:mm tt", "AM"), "h:mm tt");
        assert_eq!(twelve_hour_pattern("tt h:mm", "上午"), "tt h:mm");
        // 系统是 24 小时制：中文上午在前，英文 AM 在后
        assert_eq!(twelve_hour_pattern("H:mm", "上午"), "tt h:mm");
        assert_eq!(twelve_hour_pattern("HH:mm", "AM"), "h:mm tt");
        assert_eq!(twelve_hour_pattern("", ""), "h:mm tt");
    }

    /// 假的系统时钟，由另一个线程持有并处理消息，和真实情况（资源管理器）一样
    struct Fake {
        hwnd: isize,
        stuck: Arc<Mutex<()>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Fake {
        fn new() -> Fake {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                PeekMessageW, PM_REMOVE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_POPUP,
            };
            let (stuck, stop) = (Arc::new(Mutex::new(())), Arc::new(false.into()));
            let (gate, flag): (_, Arc<std::sync::atomic::AtomicBool>) =
                (stuck.clone(), Arc::clone(&stop));
            let (tx, rx) = channel();
            // SAFETY: 窗口属于这个线程，结束前销毁。
            let thread = std::thread::spawn(move || unsafe {
                let (class, ex) =
                    (wide("STATIC"), WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST);
                let (none, title, data) = (null_mut(), null(), null());
                let style = WS_POPUP | WS_VISIBLE;
                let menu = null_mut();
                let inst = null_mut();
                let class = class.as_ptr();
                let h =
                    CreateWindowExW(ex, class, title, style, 0, 0, 64, 40, none, menu, inst, data);
                tx.send(h as isize).unwrap();
                let mut msg: MSG = zeroed();
                while !flag.load(Ordering::Relaxed) {
                    drop(gate.lock());
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                DestroyWindow(h);
            });
            Fake { hwnd: rx.recv().unwrap(), stuck, stop, thread: Some(thread) }
        }

        fn handle(&self) -> HWND {
            self.hwnd as HWND
        }

        fn child(&self) -> HWND {
            unsafe { GetWindow(self.handle(), GW_CHILD) }
        }

        fn clips(&self) -> bool {
            let style = unsafe { GetWindowLongPtrW(self.handle(), GWL_STYLE) };
            style & WS_CLIPCHILDREN as isize != 0
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            let _ = self.thread.take().map(|t| t.join());
        }
    }

    fn wait(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    // 跑真正的时钟线程，不碰任务栏
    #[test]
    fn lives_on_a_stand_in_clock() {
        use windows_sys::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, SRCCOPY};
        // GitHub Actions 的 Windows 机器从窗口 DC 读回的是纯色，验不了像素；本机照常跑
        if std::env::var_os("GITHUB_ACTIONS").is_some() {
            eprintln!("skipped: GitHub Actions cannot read window pixels back");
            return;
        }
        let fake = Fake::new();
        assert!(!fake.clips());
        let clock = TaskbarClock::start_on(null_mut(), fake.handle(), true).expect("挂得上");
        wait(200);
        let child = fake.child();
        assert!(!child.is_null() && fake.clips());
        let picture = || {
            wait(250);
            let mut dib = Dib::new(64, 20).unwrap();
            // SAFETY: DC 取了就还。只看第二行，第一行的时间可能正好跳分
            unsafe {
                let dc = GetDC(child);
                BitBlt(dib.dc, 0, 0, 64, 20, dc, 0, 20, SRCCOPY);
                ReleaseDC(child, dc);
            }
            dib.pixels().to_vec()
        };
        let date = picture();
        assert!(date.iter().any(|p| p & 0xFFFFFF != date[0] & 0xFFFFFF), "画出了字");
        clock.set_lunar(true);
        let lunar = picture();
        assert_ne!(lunar, date, "换成了农历");
        clock.set_weather(vec!["小雨 16°".into(), "16°".into()]);
        assert_ne!(picture(), lunar, "换成了天气");
        clock.set_weather(Vec::new());
        assert_eq!(picture(), lunar, "没有天气就换回农历");
        clock.set_lunar(false);
        assert_eq!(picture(), date, "再换回日期");

        let r = clock.rect().unwrap();
        assert_eq!((r.right - r.left, r.bottom - r.top), (64, 40));
        drop(clock);
        wait(100);
        assert!(fake.child().is_null() && !fake.clips(), "撤下后不留痕迹");
    }

    // 资源管理器卡住时：主程序最多等两秒，之后那边恢复了，迟到的时钟自己撤掉
    #[test]
    fn a_stuck_taskbar_does_not_hang_the_app() {
        let fake = Fake::new();
        let blocked = fake.stuck.lock().unwrap();
        wait(50);
        let started = std::time::Instant::now();
        assert!(TaskbarClock::start_on(null_mut(), fake.handle(), true).is_none());
        let waited = started.elapsed();
        assert!((1900..3500).contains(&waited.as_millis()), "{waited:?}");
        drop(blocked);
        wait(1000);
        assert!(fake.child().is_null() && !fake.clips(), "迟到的时钟没有留下");
    }
    #[test]
    fn measuring_is_sane() {
        let dib = Dib::new(8, 8).unwrap();
        let one = measure(dib.dc, "廿", 12.0, 1.0);
        assert!((10.0..=14.0).contains(&one), "{one}");
        // 缩放后逻辑宽度基本不变
        assert!((measure(dib.dc, "廿三", 12.0, 2.0) - 2.0 * one).abs() < 2.0);
    }
}
