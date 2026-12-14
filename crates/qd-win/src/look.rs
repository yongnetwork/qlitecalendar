//! 外观：用户选的皮肤（默认跟随系统的深浅色）、高对比度，以及 Win11 的毛玻璃。

use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicUsize, Ordering};

use qd_core::settings::Skin;

use qd_ui::theme::of_skin;
use qd_ui::{Color, Theme};
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetSysColor, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, SYS_COLOR_INDEX,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};

use crate::util::{light_taskbar, personalize};

const BUILD_WIN11: u32 = 22_000;
const BUILD_WIN11_22H2: u32 = 22_621;
/// 毛玻璃上面盖一层主题底色的不透明度，保证文字清晰
const OPACITY: f32 = 0.8;

/// 当前皮肤在 Skin::ALL 里的位置。所有窗口都在主线程，但时钟线程也可能来读，用原子量
static SKIN: AtomicUsize = AtomicUsize::new(0);

/// 换皮肤。之后新建的窗口和 refresh 都按新的来
pub fn set_skin(skin: Skin) {
    let i = Skin::ALL.iter().position(|s| *s == skin).unwrap_or(0);
    SKIN.store(i, Ordering::Relaxed);
}

fn skin() -> Skin {
    Skin::ALL.get(SKIN.load(Ordering::Relaxed)).copied().unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub theme: Theme,
    /// Win10 没有系统边框，自己画
    pub border: bool,
    /// 毛玻璃底色的不透明度，None 是普通不透明窗口
    pub glass: Option<f32>,
}

/// GetVersionEx 会按清单撒谎，RtlGetVersion 不会
pub fn windows_build() -> u32 {
    // SAFETY: 只写入传入的结构体。
    unsafe {
        let mut v: OSVERSIONINFOW = zeroed();
        v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&mut v);
        v.dwBuildNumber
    }
}

fn high_contrast() -> bool {
    // SAFETY: cbSize 与实际大小一致。
    unsafe {
        let mut hc: HIGHCONTRASTW = zeroed();
        hc.cbSize = size_of::<HIGHCONTRASTW>() as u32;
        let ok = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0);
        ok != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

fn sys_color(index: SYS_COLOR_INDEX) -> Color {
    // SAFETY: 无副作用。COLORREF 是 0x00BBGGRR。
    let c = unsafe { GetSysColor(index) };
    Color((c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF))
}

impl Look {
    /// glass_wanted：毛玻璃只在 Win11 22H2 以上、系统开启透明效果时才真正启用
    pub fn current(glass_wanted: bool) -> Look {
        let build = windows_build();
        if high_contrast() {
            let theme = Theme::high_contrast(
                sys_color(COLOR_WINDOW),
                sys_color(COLOR_WINDOWTEXT),
                sys_color(COLOR_GRAYTEXT),
                sys_color(COLOR_HIGHLIGHT),
                sys_color(COLOR_HIGHLIGHTTEXT),
            );
            return Look { theme, border: true, glass: None };
        }
        let glass = glass_wanted
            && build >= BUILD_WIN11_22H2
            && personalize("EnableTransparency").unwrap_or(1) != 0;
        Look {
            theme: of_skin(skin(), light_taskbar()),
            border: build < BUILD_WIN11,
            glass: glass.then_some(OPACITY),
        }
    }

    /// 把窗口属性设成这个外观。系统不支持毛玻璃时退回不透明。
    pub fn apply(mut self, hwnd: HWND) -> Look {
        // 老系统不认识的属性会返回错误，忽略即可
        set_dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, DWMWCP_ROUND);
        let dark = self.theme.is_dark();
        set_dwm(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, i32::from(dark));
        if self.glass.is_some() {
            let kind = DWMSBT_TRANSIENTWINDOW;
            let ok = set_dwm(hwnd, DWMWA_SYSTEMBACKDROP_TYPE as u32, kind) && extend(hwnd, -1);
            if !ok {
                self.glass = None;
            }
        }
        self
    }
}

/// 让整个客户区参与系统合成，像素的透明度才会生效
fn extend(hwnd: HWND, m: i32) -> bool {
    let margins = MARGINS { cxLeftWidth: m, cxRightWidth: m, cyTopHeight: m, cyBottomHeight: m };
    // SAFETY: hwnd 有效。
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0 }
}

pub fn set_dwm(hwnd: HWND, attribute: u32, value: i32) -> bool {
    // SAFETY: 用到的属性都是 4 字节。
    unsafe { DwmSetWindowAttribute(hwnd, attribute, (&raw const value).cast(), 4) >= 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_number_is_real() {
        assert!(windows_build() >= 10_240, "{}", windows_build());
    }

    #[test]
    fn glass_needs_win11_22h2() {
        let look = Look::current(true);
        if windows_build() < BUILD_WIN11_22H2 {
            assert_eq!(look.glass, None);
        }
        assert_eq!(Look::current(false).glass, None);
        assert_eq!(look.border, windows_build() < BUILD_WIN11 || high_contrast());
    }
}
