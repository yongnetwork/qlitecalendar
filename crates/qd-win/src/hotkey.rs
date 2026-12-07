//! 全局快捷键的注册，以及把按键消息转成组合键。

use qd_core::hotkey::Hotkey;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    VK_CONTROL, VK_F1, VK_MENU, VK_SHIFT,
};

const ID: i32 = 1;

fn vk(h: Hotkey) -> u16 {
    match h.key {
        n @ 1..=12 => VK_F1 + u16::from(n) - 1,
        c => u16::from(c),
    }
}

/// 换成新的快捷键（None 是不用）。返回是否成功，失败多半是被别的程序占用
pub fn register(hwnd: HWND, hotkey: Option<Hotkey>) -> bool {
    // SAFETY: hwnd 属于当前线程；没注册过时注销会失败，无妨。
    unsafe {
        UnregisterHotKey(hwnd, ID);
        let Some(h) = hotkey else { return true };
        let flag = |on: bool, f: u32| if on { f } else { 0 };
        let mods = flag(h.ctrl, MOD_CONTROL) | flag(h.alt, MOD_ALT) | flag(h.shift, MOD_SHIFT);
        RegisterHotKey(hwnd, ID, mods | MOD_NOREPEAT, u32::from(vk(h))) != 0
    }
}

/// 按键消息对应的组合键；单独的修饰键、不支持的键返回 None
pub fn from_key(key: u16) -> Option<Hotkey> {
    let code = match key {
        // 虚拟键码里数字和字母就是它们的 ASCII
        0x30..=0x39 | 0x41..=0x5A => key as u8,
        _ if (VK_F1..VK_F1 + 12).contains(&key) => (key - VK_F1 + 1) as u8,
        _ => return None,
    };
    // SAFETY: 只读取按键状态。
    let down = |k: u16| unsafe { GetKeyState(i32::from(k)) < 0 };
    Some(Hotkey { ctrl: down(VK_CONTROL), alt: down(VK_MENU), shift: down(VK_SHIFT), key: code })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_codes_round_trip() {
        for key in 0..=0xFFu16 {
            if let Some(h) = from_key(key) {
                assert_eq!(vk(h), key);
            }
        }
        assert!(from_key(VK_CONTROL).is_none() && from_key(VK_F1 + 12).is_none());
    }
}
