//! 报时时屏幕中间的时间卡片。到点才建窗口，淡出后销毁，平时不占任何资源。
//! 不抢焦点、不进任务栏，点一下提前关掉。
//! 显示期间一直压在最上面：别的置顶窗口（日历弹窗、截图工具、其他程序的"总在最前"）
//! 后来居上也会被它再盖回去；只有全屏程序例外，中途有程序全屏就直接关掉。

use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use qd_ui::announce::{frame, paint, SIZE};
use qd_ui::Rect;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, MonitorFromPoint, UpdateWindow, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, KillTimer, LoadCursorW,
    RegisterClassW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, CS_DROPSHADOW,
    HWND_TOPMOST, IDC_HAND, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
    WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_LBUTTONUP, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::chime::fullscreen;
use crate::look::Look;
use crate::render_gdi::{draw, Dib};
use crate::util::wide;

const CLASS: &str = "QingDian.Calendar.Announce";
const TIMER_FRAME: usize = 1;
/// 隔一会儿看看有没有被别的置顶窗口盖住、有没有程序进了全屏
const TIMER_TOP: usize = 2;
const TOP_EVERY_MS: u32 = 250;

struct Card {
    hwnd: HWND,
    dib: Dib,
    shown_at: u64,
}

thread_local! {
    static CARD: RefCell<Option<Card>> = const { RefCell::new(None) };
    static REGISTERED: RefCell<bool> = const { RefCell::new(false) };
}

fn tick() -> u64 {
    // SAFETY: 无参数，不会失败。
    unsafe { GetTickCount64() }
}

fn register() -> bool {
    REGISTERED.with(|r| {
        if !*r.borrow() {
            // SAFETY: 常规窗口类注册，字符串在调用期间有效。
            unsafe {
                let class = wide(CLASS);
                let mut wc: WNDCLASSW = zeroed();
                // Win10 的阴影靠窗口类；Win11 由系统给圆角窗口加阴影
                wc.style = CS_DROPSHADOW;
                wc.lpfnWndProc = Some(wnd_proc);
                wc.hInstance = GetModuleHandleW(null());
                wc.hCursor = LoadCursorW(null_mut(), IDC_HAND);
                wc.lpszClassName = class.as_ptr();
                *r.borrow_mut() = RegisterClassW(&wc) != 0;
            }
        }
        *r.borrow()
    })
}

/// 在鼠标所在屏幕的正中显示。已经有一张就换成新的
pub fn show(hour: u32, minute: u32) {
    close();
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
        let y = work.top + (work.bottom - work.top - h) / 2;

        let look = Look::current(false);
        let list = paint(hour, minute, &look.theme, look.border);
        let Some(mut dib) = Dib::new(w, h) else { return };
        draw(&mut dib, &list, scale, Rect::new(0.0, 0.0, SIZE.0, SIZE.1));

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            wide(CLASS).as_ptr(),
            wide(qd_core::APP_NAME).as_ptr(),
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
        look.apply(hwnd);
        SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA);
        CARD.set(Some(Card { hwnd, dib, shown_at: tick() }));
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        UpdateWindow(hwnd);
        stay_on_top(hwnd);
        SetTimer(hwnd, TIMER_TOP, TOP_EVERY_MS, None);
        next_frame(hwnd);
    }
}

/// 回到置顶窗口的最上层，不抢焦点
fn stay_on_top(hwnd: HWND) {
    if fullscreen() {
        close();
        return;
    }
    // SAFETY: hwnd 是当前的卡片窗口。
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
    }
}

/// 按出现了多久调不透明度，约好下一帧；时间到了就关
fn next_frame(hwnd: HWND) {
    let shown_at = CARD.with(|c| c.try_borrow().ok()?.as_ref().map(|c| c.shown_at));
    let Some(shown_at) = shown_at else { return };
    match frame(tick().saturating_sub(shown_at)) {
        // SAFETY: hwnd 是当前的卡片窗口；同一编号的定时器会被替换。
        Some((alpha, wait)) => unsafe {
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
            SetTimer(hwnd, TIMER_FRAME, wait.max(1) as u32, None);
        },
        None => close(),
    }
}

pub fn close() {
    // 先取出来再销毁：DestroyWindow 会同步送来消息
    let Some(card) = CARD.with(|c| c.try_borrow_mut().ok()?.take()) else { return };
    // SAFETY: 窗口由 show 创建，属于当前线程。
    unsafe {
        KillTimer(card.hwnd, TIMER_FRAME);
        KillTimer(card.hwnd, TIMER_TOP);
        DestroyWindow(card.hwnd);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            CARD.with(|c| {
                if let Some(card) = c.try_borrow().ok().as_ref().and_then(|c| c.as_ref()) {
                    card.dib.blit_to(dc);
                }
            });
            EndPaint(hwnd, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == TIMER_FRAME => next_frame(hwnd),
        WM_TIMER if wp == TIMER_TOP => stay_on_top(hwnd),
        // 点一下提前关；屏幕变了位置就不准了
        WM_LBUTTONUP | WM_DISPLAYCHANGE => close(),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
