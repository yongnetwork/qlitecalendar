use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FlashWindowEx, SetForegroundWindow, FLASHWINFO, FLASHW_STOP,
};

/// 转成以 0 结尾的 UTF-16 字符串
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// 写进固定长度的缓冲区，放不下就截断；结尾一定是 0，也不会切断一个代理对。
pub fn copy_wide(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let cap = dst.len().saturating_sub(1);
    let mut len = 0;
    for ch in s.chars() {
        let n = ch.len_utf16();
        if len + n > cap {
            break;
        }
        ch.encode_utf16(&mut dst[len..len + n]);
        len += n;
    }
}

/// 把窗口放到前台。系统不允许抢前台时，会改成让窗口闪烁提醒，而且窗口隐藏之后
/// 还一直闪，每秒唤醒进程两次；所以紧接着取消闪烁。
///
/// # Safety
/// hwnd 是当前线程的窗口。
pub unsafe fn take_foreground(hwnd: HWND) {
    SetForegroundWindow(hwnd);
    stop_flashing(hwnd);
}

/// # Safety
/// hwnd 是当前线程的窗口。
pub unsafe fn stop_flashing(hwnd: HWND) {
    let info = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd,
        dwFlags: FLASHW_STOP,
        uCount: 0,
        dwTimeout: 0,
    };
    FlashWindowEx(&info);
}

/// 读取系统个性化设置里的开关
pub fn personalize(name: &str) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    // SAFETY: 缓冲区大小与类型限定一致。
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (err == 0).then_some(value)
}

/// 任务栏是否浅色（系统自带的日历弹窗也跟随这个设置）。读不到时是老版本，默认深色。
pub fn light_taskbar() -> bool {
    personalize("SystemUsesLightTheme") == Some(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_wide_truncates_and_terminates() {
        let mut buf = [0xFFFF_u16; 4];
        copy_wide(&mut buf, "轻点日历");
        assert_eq!(String::from_utf16_lossy(&buf[..3]), "轻点日");
        assert_eq!(buf[3], 0);
    }

    #[test]
    fn copy_wide_keeps_surrogate_pairs_whole() {
        let mut buf = [0xFFFF_u16; 3];
        copy_wide(&mut buf, "a😀");
        assert_eq!(buf, [u16::from(b'a'), 0, 0]);
    }
}
