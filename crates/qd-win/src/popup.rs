//! 日历弹窗。窗口常驻但隐藏；界面状态和画面位图只在显示期间存在，关掉就释放。

use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use qd_core::calendar::Holidays;
use qd_ui::layout::{Layout, Mode};
use qd_ui::placement::{place, IRect};
use qd_ui::view::Page;
use qd_ui::{paint, Act, DisplayList, Point, Prefs, Rect, Response, View};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAK;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromRect, UpdateWindow,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, KillTimer, LoadCursorW, RegisterClassW, SetTimer, SetWindowPos, ShowWindow,
    CS_DROPSHADOW, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSW,
    WNDPROC, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::clock;
use crate::look::{set_dwm, Look};
use crate::render_gdi::{draw, draw_translucent, pixel_clip, Dib};
use crate::util::{stop_flashing, take_foreground, wide};

/// 弹窗与任务栏、屏幕边缘的距离（逻辑像素）
const MARGIN: f32 = 8.0;
/// 走秒的定时器，只在显示期间存在
const TIMER_SECOND: usize = 1;
/// 点托盘图标时，系统先让弹窗失去焦点（弹窗因此关闭），随后才送来这次点击。
/// 不处理的话，想关弹窗的这一下会把它重新打开。
/// 在按下鼠标时判断，而不是松开时，按住不放再久也不会误判。
#[derive(Default)]
struct ClickGuard {
    lost_focus_at: Cell<Option<u64>>,
    swallow: Cell<bool>,
}

impl ClickGuard {
    const WINDOW_MS: u64 = 300;

    fn lost_focus(&self, now: u64) {
        self.lost_focus_at.set(Some(now));
    }

    fn mouse_down(&self, now: u64, visible: bool) {
        let just_closed =
            self.lost_focus_at.get().is_some_and(|t| now.saturating_sub(t) < Self::WINDOW_MS);
        self.swallow.set(visible || just_closed);
    }

    /// 这次点击是否应该打开弹窗（只在弹窗已关闭时询问）
    fn should_open(&self) -> bool {
        !self.swallow.replace(false)
    }
}

/// 一次显示期间的全部状态
struct Session {
    view: View,
    look: Look,
    list: DisplayList,
    dib: Dib,
    scale: f32,
    tracking_leave: bool,
}

impl Session {
    fn draw(&mut self, area: Rect) {
        match self.look.glass {
            Some(opacity) => draw_translucent(&mut self.dib, &self.list, self.scale, area, opacity),
            None => draw(&mut self.dib, &self.list, self.scale, area),
        }
    }

    /// 按当前状态重画有变化的部分，返回窗口上需要更新的像素范围
    fn repaint(&mut self, holidays: &Holidays) -> Option<RECT> {
        let new = paint(&self.view, holidays, &self.look.theme, self.look.border);
        let area = new.damage(&self.list)?;
        self.list = new;
        self.draw(area);
        let [left, top, right, bottom] = pixel_clip(&self.dib, area, self.scale);
        Some(RECT { left, top, right, bottom })
    }
}

pub struct Popup {
    hwnd: HWND,
    glass_wanted: bool,
    visible: Cell<bool>,
    session: RefCell<Option<Session>>,
    guard: ClickGuard,
}

impl Popup {
    pub fn new(wnd_proc: WNDPROC, glass_wanted: bool) -> Option<Popup> {
        // SAFETY: 常规窗口注册与创建，字符串在调用期间有效。
        unsafe {
            let class = wide("QingDian.Calendar.Popup");
            let mut wc: WNDCLASSW = zeroed();
            // Win10 的阴影靠窗口类；Win11 由系统给圆角窗口加阴影
            wc.style = CS_DROPSHADOW;
            wc.lpfnWndProc = wnd_proc;
            wc.hInstance = GetModuleHandleW(null());
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.lpszClassName = class.as_ptr();
            if RegisterClassW(&wc) == 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.as_ptr(),
                wide(qd_core::APP_NAME).as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            (!hwnd.is_null()).then(|| Popup {
                hwnd,
                glass_wanted,
                visible: Cell::new(false),
                session: RefCell::new(None),
                guard: ClickGuard::default(),
            })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn tray_mouse_down(&self) {
        self.guard.mouse_down(tick(), self.visible.get());
    }

    /// 双击的第二下：第二次按下已让弹窗关闭，松开时应当重新打开
    pub fn tray_double_click(&self) {
        self.guard.swallow.set(false);
    }

    pub fn tray_click(&self, anchor: IRect, holidays: &Holidays, prefs: Prefs) {
        if self.visible.get() {
            self.guard.swallow.set(false);
            self.hide();
        } else if self.guard.should_open() {
            self.show(anchor, holidays, prefs, Page::Days);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible.get()
    }

    pub fn show(&self, anchor: IRect, holidays: &Holidays, prefs: Prefs, page: Page) {
        // SAFETY: 指针都指向局部变量；hwnd 属于当前线程。
        unsafe {
            let rc = RECT {
                left: anchor.left,
                top: anchor.top,
                right: anchor.right,
                bottom: anchor.bottom,
            };
            let monitor = MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut mi) == 0 {
                return;
            }
            let (mut dpi, mut dpi_y) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            let scale = dpi as f32 / 96.0;
            let px = |v: f32| (v * scale).round() as i32;
            let (screen, work) = (irect(mi.rcMonitor), irect(mi.rcWork));
            let room = work.bottom - work.top - 2 * px(MARGIN);
            // 放得下的最大一档；都放不下也只能用最小的
            let fits = |m: &Mode| px(Layout::new(*m, prefs.settings.weather).size.1) <= room;
            let mode = Mode::ALL.into_iter().find(fits).unwrap_or(Mode::Compact);

            let (today, now, to_next_second) = clock::local_now();
            let mut view = View::new(today, now, mode, prefs);
            view.page = page;
            let (w, h) = (px(view.layout.size.0), px(view.layout.size.1));
            let (x, y) = place(anchor, screen, work, (w, h), px(MARGIN));
            let look = Look::current(self.glass_wanted).apply(self.hwnd);
            let Some(dib) = Dib::new(w, h) else { return };
            let list = paint(&view, holidays, &look.theme, look.border);
            let full = Rect::new(0.0, 0.0, list.size.0, list.size.1);
            let mut session = Session { view, look, list, dib, scale, tracking_leave: false };
            session.draw(full);
            self.session.replace(Some(session));

            // 先隐身显示，画好第一帧再现身，不会闪一下空白。
            // 激活窗口比较慢（要和原来的前台程序交接），放到现身之后
            set_dwm(self.hwnd, DWMWA_CLOAK as u32, 1);
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
            self.visible.set(true);
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
            set_dwm(self.hwnd, DWMWA_CLOAK as u32, 0);
            SetTimer(self.hwnd, TIMER_SECOND, to_next_second, None);
            take_foreground(self.hwnd);
        }
    }

    /// 把一次输入交给界面，按结果重画或关闭。没在显示时什么都不做。
    /// 需要主程序执行的动作返回给调用者。
    #[must_use]
    pub fn input(&self, holidays: &Holidays, f: impl FnOnce(&mut View) -> Response) -> Option<Act> {
        let (response, dirty) = self.with_session(|s| {
            let response = f(&mut s.view);
            let draw = matches!(response, Response::Redraw | Response::Act(_));
            (response, if draw { s.repaint(holidays) } else { None })
        })?;
        self.invalidate(dirty);
        match response {
            Response::Close => self.hide(),
            Response::Act(act) => return Some(act),
            Response::None | Response::Redraw => {}
        }
        None
    }

    /// 设置、状态或放假安排变了，正在显示就更新
    pub fn set_prefs(&self, holidays: &Holidays, prefs: Prefs) {
        let _ = self.input(holidays, |v| {
            v.set_prefs(prefs);
            Response::Redraw
        });
    }

    /// 正在等用户按下新的快捷键
    pub fn capturing(&self) -> bool {
        self.with_session(|s| s.view.capturing) == Some(true)
    }

    /// 借用只在闭包期间存在，闭包里不要调用会发消息的系统函数
    fn with_session<R>(&self, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
        self.session.try_borrow_mut().ok()?.as_mut().map(f)
    }

    fn invalidate(&self, dirty: Option<RECT>) {
        if let Some(rc) = dirty {
            // SAFETY: hwnd 有效。
            unsafe { InvalidateRect(self.hwnd, &rc, 0) };
        }
    }

    /// 窗口内的物理像素换算成逻辑坐标
    pub fn point(&self, x: i32, y: i32) -> Point {
        let scale = self.with_session(|s| s.scale).unwrap_or(1.0);
        Point { x: x as f32 / scale, y: y as f32 / scale }
    }

    pub fn mouse_move(&self, holidays: &Holidays, p: Point) {
        // 系统只在要求之后才报告鼠标离开，而且只报一次
        if self.with_session(|s| !std::mem::replace(&mut s.tracking_leave, true)) == Some(true) {
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: 结构体完整初始化。
            unsafe { TrackMouseEvent(&mut t) };
        }
        let _ = self.input(holidays, |v| v.mouse_move(p));
    }

    pub fn mouse_leave(&self, holidays: &Holidays) {
        self.with_session(|s| s.tracking_leave = false);
        let _ = self.input(holidays, View::mouse_leave);
    }

    /// 走秒。每次都按真实时间对齐到下一秒，不会越走越偏
    pub fn tick(&self, holidays: &Holidays) {
        let (today, now, to_next_second) = clock::local_now();
        if self.visible.get() {
            // SAFETY: hwnd 有效；同一编号会替换原来的定时器。
            unsafe { SetTimer(self.hwnd, TIMER_SECOND, to_next_second, None) };
        }
        let _ = self.input(holidays, |v| {
            v.tick(today, now);
            Response::Redraw
        });
    }

    /// 日期或系统外观变了，正在显示就更新
    pub fn refresh(&self, holidays: &Holidays) {
        if !self.visible.get() {
            return;
        }
        let look = Look::current(self.glass_wanted).apply(self.hwnd);
        let changed = self.with_session(|s| {
            let changed = s.look != look;
            if changed {
                s.look = look;
                s.list = paint(&s.view, holidays, &look.theme, look.border);
                s.draw(Rect::new(0.0, 0.0, s.list.size.0, s.list.size.1));
            }
            changed
        });
        if changed == Some(true) {
            // SAFETY: hwnd 有效。
            unsafe { InvalidateRect(self.hwnd, null(), 0) };
        }
        self.tick(holidays);
    }

    pub fn on_paint(&self) {
        // SAFETY: BeginPaint 与 EndPaint 配对；DC 已裁剪到需要更新的范围。
        unsafe {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(self.hwnd, &mut ps);
            if let Ok(session) = self.session.try_borrow() {
                if let Some(s) = session.as_ref() {
                    s.dib.blit_to(dc);
                }
            }
            EndPaint(self.hwnd, &ps);
        }
    }

    pub fn focus_lost(&self) {
        if self.visible.get() {
            self.guard.lost_focus(tick());
            self.hide();
        }
    }

    pub fn hide(&self) {
        // 先改状态：SW_HIDE 会同步触发失焦消息，避免重入
        if self.visible.replace(false) {
            // SAFETY: hwnd 有效。
            unsafe {
                KillTimer(self.hwnd, TIMER_SECOND);
                ShowWindow(self.hwnd, SW_HIDE);
                stop_flashing(self.hwnd);
            }
            self.session.replace(None);
        }
    }
}

fn tick() -> u64 {
    // SAFETY: 无参数，不会失败。
    unsafe { GetTickCount64() }
}

fn irect(r: RECT) -> IRect {
    IRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_that_closed_the_popup_does_not_reopen_it() {
        let g = ClickGuard::default();
        g.lost_focus(1000);
        g.mouse_down(1010, false);
        assert!(!g.should_open());
        // 下一次点击正常打开
        g.mouse_down(5000, false);
        assert!(g.should_open());
    }

    #[test]
    fn focus_lost_after_mouse_down_is_also_swallowed() {
        let g = ClickGuard::default();
        g.mouse_down(1000, true);
        g.lost_focus(1005);
        assert!(!g.should_open());
    }

    #[test]
    fn first_click_after_boot_opens() {
        let g = ClickGuard::default();
        g.mouse_down(10, false);
        assert!(g.should_open());
    }

    #[test]
    fn later_click_opens() {
        let g = ClickGuard::default();
        g.lost_focus(1000);
        g.mouse_down(1300, false);
        assert!(g.should_open());
    }
}
