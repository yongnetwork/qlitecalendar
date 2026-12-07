//! 托盘图标：每天画日期数字，悬停显示完整日期。

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use qd_core::Date;
use qd_ui::placement::IRect;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, FindWindowW, GetCursorPos, HICON, SM_CXSMICON, WM_APP,
};

use crate::tray_icon;
use crate::util::{copy_wide, light_taskbar, wide};

/// 托盘事件回调消息
pub const WM_TRAY: u32 = WM_APP + 1;

const TRAY_ID: u32 = 1;

pub struct Tray {
    hwnd: HWND,
    icon: Cell<HICON>,
    date: Cell<Date>,
    /// 现有图标是按什么画的：几号、尺寸、浅色任务栏、只有数字
    drawn: Cell<(u32, i32, bool, bool)>,
}

/// 任务栏所在屏幕的小图标尺寸
fn icon_size() -> i32 {
    // SAFETY: 找不到任务栏时用系统 DPI。
    unsafe {
        let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        let dpi = if bar.is_null() { 0 } else { GetDpiForWindow(bar) };
        GetSystemMetricsForDpi(SM_CXSMICON, if dpi == 0 { GetDpiForSystem() } else { dpi })
    }
}

impl Tray {
    pub fn new(hwnd: HWND, date: Date, plain: bool) -> Self {
        let drawn = (date.day, icon_size(), light_taskbar(), plain);
        let icon = tray_icon::create(drawn.0, drawn.1, drawn.2, drawn.3);
        Tray { hwnd, icon: Cell::new(icon), date: Cell::new(date), drawn: Cell::new(drawn) }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW 是纯数据结构，全 0 合法。
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ID;
        nid
    }

    fn data_with_content(&self) -> NOTIFYICONDATAW {
        let mut nid = self.data();
        nid.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        nid.hIcon = self.icon.get();
        copy_wide(&mut nid.szTip, &qd_core::calendar::tooltip(self.date.get()));
        nid
    }

    /// 开机自启时资源管理器可能还没就绪，失败不算错误：
    /// 任务栏建好后会广播 TaskbarCreated，那时会再加一次。
    pub fn add(&self) -> bool {
        let mut nid = self.data_with_content();
        nid.uFlags |= NIF_MESSAGE;
        nid.uCallbackMessage = WM_TRAY;
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: nid 已完整初始化。
        unsafe {
            // 进程可能比任务栏的记录活得久（例如 DPI 变化也会广播 TaskbarCreated），先删再加
            Shell_NotifyIconW(NIM_DELETE, &nid);
            Shell_NotifyIconW(NIM_ADD, &nid) != 0 && Shell_NotifyIconW(NIM_SETVERSION, &nid) != 0
        }
    }

    /// 日期、任务栏主题或缩放变化后重画。系统的设置广播很杂，多数与图标无关，没变就不动
    pub fn refresh(&self, date: Date, plain: bool) {
        let wanted = (date.day, icon_size(), light_taskbar(), plain);
        if self.date.replace(date) == date && self.drawn.get() == wanted {
            return;
        }
        let icon = tray_icon::create(wanted.0, wanted.1, wanted.2, wanted.3);
        if icon.is_null() {
            return; // 资源不足，保留旧图标，下次再试
        }
        self.drawn.set(wanted);
        let old = self.icon.replace(icon);
        // SAFETY: Shell 会复制一份图标，更新后旧的可以销毁。
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.data_with_content());
            DestroyIcon(old);
        }
    }

    /// 图标在屏幕上的位置。图标被收进"^"时系统返回的是"^"按钮的位置，正好可用。
    pub fn rect(&self) -> IRect {
        // SAFETY: 指针都指向局部变量。
        unsafe {
            let mut id: NOTIFYICONIDENTIFIER = zeroed();
            id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
            id.hWnd = self.hwnd;
            id.uID = TRAY_ID;
            let mut r: RECT = zeroed();
            if Shell_NotifyIconGetRect(&id, &mut r) >= 0 && r.right > r.left {
                return IRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
            }
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            IRect { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 }
        }
    }

    /// 暂时收起图标，之后可以再 add
    pub fn hide(&self) {
        // SAFETY: 没有图标时删除会失败，无妨。
        unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }

    /// 删除托盘图标。可重复调用。
    pub fn remove(&self) {
        let icon = self.icon.replace(null_mut());
        if !icon.is_null() {
            // SAFETY: 图标由本对象创建，只销毁一次。
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.data());
                DestroyIcon(icon);
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
    }
}
