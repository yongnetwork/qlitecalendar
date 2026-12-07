//! 未来天气窗口。点日历上的天气才建，关掉就销毁，平时不占资源。
//! 没有标题栏：空白处按住可以拖动，右上角或 Esc 关闭。不进任务栏，不置顶。
//! "切换城市"在窗口里换成天气设置；改设置交给主窗口去做（发 WM_FORECAST_ACT），
//! 改完主窗口再调 update 把新的设置和天气送回来。

use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use qd_core::Date;
use qd_ui::forecast::{paint, Forecast, Hit, Screen, SIZE};
use qd_ui::{Act, DisplayList, Point, Prefs, Rect};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ScreenToClient,
    UpdateWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, LoadCursorW, PostMessageW,
    RegisterClassW, SetWindowPos, ShowWindow, CS_DROPSHADOW, HTCAPTION, HTCLIENT, IDC_ARROW,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_APP, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::look::Look;
use crate::render_gdi::{draw, pixel_clip, Dib};
use crate::util::{take_foreground, wide};

/// 发给主窗口：设置页上点了东西，用 take_acts 取
pub const WM_FORECAST_ACT: u32 = WM_APP + 20;
const CLASS: &str = "QingDian.Calendar.Forecast";
const WM_MOUSELEAVE: u32 = 0x02A3;

struct Win {
    hwnd: HWND,
    owner: HWND,
    prefs: Prefs,
    today: Date,
    screen: Screen,
    hover: Option<Hit>,
    tracking: bool,
    look: Look,
    scale: f32,
    list: DisplayList,
    dib: Dib,
}

impl Win {
    fn forecast(&self) -> Forecast<'_> {
        Forecast { prefs: &self.prefs, today: self.today, screen: self.screen, hover: self.hover }
    }

    /// 换页：原来悬停的东西不在了，等鼠标再动
    fn go(&mut self, screen: Screen) -> Option<RECT> {
        (self.screen, self.hover) = (screen, None);
        self.repaint(false)
    }

    /// 按当前状态重画有变化的部分，返回要刷新的像素范围；full 是整个重画
    fn repaint(&mut self, full: bool) -> Option<RECT> {
        let new = paint(&self.forecast(), &self.look.theme, self.look.border);
        let area =
            if full { Some(Rect::new(0.0, 0.0, SIZE.0, SIZE.1)) } else { new.damage(&self.list) }?;
        self.list = new;
        draw(&mut self.dib, &self.list, self.scale, area);
        let [left, top, right, bottom] = pixel_clip(&self.dib, area, self.scale);
        Some(RECT { left, top, right, bottom })
    }

    fn point(&self, x: i32, y: i32) -> Point {
        Point { x: x as f32 / self.scale, y: y as f32 / self.scale }
    }
}

thread_local! {
    static WIN: RefCell<Option<Win>> = const { RefCell::new(None) };
    static REGISTERED: RefCell<bool> = const { RefCell::new(false) };
    /// 等主窗口执行的动作
    static ACTS: RefCell<Vec<Act>> = const { RefCell::new(Vec::new()) };
}

/// 主窗口收到 WM_FORECAST_ACT 后来取
pub fn take_acts() -> Vec<Act> {
    ACTS.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// 借用只在闭包期间存在，闭包里不要调用会发消息的系统函数
fn with<R>(f: impl FnOnce(&mut Win) -> R) -> Option<R> {
    WIN.with(|w| w.try_borrow_mut().ok()?.as_mut().map(f))
}

fn invalidate(dirty: Option<(HWND, Option<RECT>)>) {
    if let Some((hwnd, Some(rc))) = dirty {
        // SAFETY: hwnd 是本模块的窗口。
        unsafe { InvalidateRect(hwnd, &rc, 0) };
    }
}

fn register() -> bool {
    REGISTERED.with(|r| {
        if !*r.borrow() {
            // SAFETY: 常规窗口类注册，字符串在调用期间有效。
            unsafe {
                let class = wide(CLASS);
                let mut wc: WNDCLASSW = zeroed();
                wc.style = CS_DROPSHADOW;
                wc.lpfnWndProc = Some(wnd_proc);
                wc.hInstance = GetModuleHandleW(null());
                wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
                wc.lpszClassName = class.as_ptr();
                *r.borrow_mut() = RegisterClassW(&wc) != 0;
            }
        }
        *r.borrow()
    })
}

/// 在鼠标所在屏幕的正中打开预报；已经开着就换成最新的数据并提到前面
pub fn show(owner: HWND, prefs: Prefs, today: Date) {
    if let Some(hwnd) = with(|w| w.hwnd) {
        update(prefs, today);
        // SAFETY: 窗口属于当前线程。
        unsafe { take_foreground(hwnd) };
        return;
    }
    if !register() {
        return;
    }
    // SAFETY: 指针都指向局部变量；窗口属于当前线程，由 close 销毁。
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return;
        }
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let scale = dpi as f32 / 96.0;
        let (w, h) = ((SIZE.0 * scale).round() as i32, (SIZE.1 * scale).round() as i32);
        let work = mi.rcWork;
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + ((work.bottom - work.top - h) / 2).max(0);

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            wide(CLASS).as_ptr(),
            wide("未来天气").as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        let look = Look::current(false).apply(hwnd);
        let Some(dib) = Dib::new(w, h) else {
            DestroyWindow(hwnd);
            return;
        };
        let list = DisplayList { size: SIZE, background: look.theme.background, cmds: Vec::new() };
        let mut win = Win {
            hwnd,
            owner,
            prefs,
            today,
            screen: Screen::Now,
            hover: None,
            tracking: false,
            look,
            scale,
            list,
            dib,
        };
        win.repaint(true);
        WIN.set(Some(win));
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        take_foreground(hwnd);
    }
}

/// 天气或设置变了，开着就换上
pub fn update(prefs: Prefs, today: Date) {
    let dirty = with(|w| {
        if w.prefs == prefs && w.today == today {
            return (w.hwnd, None);
        }
        (w.prefs, w.today) = (prefs, today);
        (w.hwnd, w.repaint(false))
    });
    invalidate(dirty);
}

/// 点了或按了 Esc 之后：关窗口，或者换页、把动作交给主窗口
fn press(hit: Hit) {
    let Some((owner, press)) = with(|w| (w.owner, w.forecast().press(hit))) else { return };
    if press.close {
        close();
        return;
    }
    invalidate(with(|w| (w.hwnd, w.go(press.screen))));
    if let Some(act) = press.act {
        ACTS.with(|a| a.borrow_mut().push(act));
        // SAFETY: owner 是主窗口，活得比本窗口长。
        unsafe { PostMessageW(owner, WM_FORECAST_ACT, 0, 0) };
    }
}

fn escape() {
    match with(|w| w.forecast().back()) {
        Some(Some(screen)) => invalidate(with(|w| (w.hwnd, w.go(screen)))),
        _ => close(),
    }
}

/// 系统深浅色变了
pub fn refresh() {
    let Some(hwnd) = with(|w| w.hwnd) else { return };
    let look = Look::current(false).apply(hwnd);
    let dirty = with(|w| {
        w.look = look;
        (w.hwnd, w.repaint(true))
    });
    invalidate(dirty);
}

pub fn close() {
    // 先取出来再销毁：DestroyWindow 会同步送来消息
    let Some(win) = WIN.with(|w| w.try_borrow_mut().ok()?.take()) else { return };
    // SAFETY: 窗口由 show 创建，属于当前线程。
    unsafe { DestroyWindow(win.hwnd) };
}

fn set_hover(hover: Option<Hit>) {
    let dirty = with(|w| {
        if w.hover == hover {
            return (w.hwnd, None);
        }
        w.hover = hover;
        (w.hwnd, w.repaint(false))
    });
    invalidate(dirty);
}

/// 换到缩放不同的屏幕：按新的缩放重画，用系统建议的位置和大小
unsafe fn dpi_changed(hwnd: HWND, suggested: &RECT) {
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
    let (w, h) = ((SIZE.0 * scale).round() as i32, (SIZE.1 * scale).round() as i32);
    let ok = with(|win| match Dib::new(w, h) {
        Some(dib) => {
            (win.dib, win.scale) = (dib, scale);
            win.repaint(true);
            true
        }
        None => false,
    });
    if ok == Some(true) {
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(hwnd, null_mut(), suggested.left, suggested.top, w, h, flags);
        InvalidateRect(hwnd, null(), 0);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let client = || Point { x: f32::from(lp as i16), y: f32::from((lp >> 16) as i16) };
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            WIN.with(|w| {
                if let Some(win) = w.try_borrow().ok().as_ref().and_then(|w| w.as_ref()) {
                    win.dib.blit_to(dc);
                }
            });
            EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return 1,
        // 按钮以外的地方当标题栏，按住就能拖
        WM_NCHITTEST => {
            let hit = DefWindowProcW(hwnd, msg, wp, lp);
            if hit as u32 != HTCLIENT {
                return hit;
            }
            let mut pt = POINT { x: i32::from(lp as i16), y: i32::from((lp >> 16) as i16) };
            ScreenToClient(hwnd, &mut pt);
            let on_button = with(|w| w.forecast().hit(w.point(pt.x, pt.y)).is_some());
            return if on_button == Some(true) { HTCLIENT as isize } else { HTCAPTION as isize };
        }
        WM_MOUSEMOVE => {
            let p = client();
            let start = with(|w| {
                let start = !std::mem::replace(&mut w.tracking, true);
                (start, w.forecast().hit(w.point(p.x as i32, p.y as i32)))
            });
            let Some((start, hover)) = start else { return 0 };
            if start {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut t);
            }
            set_hover(hover);
        }
        WM_MOUSELEAVE => {
            with(|w| w.tracking = false);
            set_hover(None);
        }
        WM_LBUTTONUP => {
            let p = client();
            if let Some(Some(hit)) = with(|w| w.forecast().hit(w.point(p.x as i32, p.y as i32))) {
                press(hit);
            }
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => escape(),
        WM_DPICHANGED => dpi_changed(hwnd, &*(lp as *const RECT)),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
