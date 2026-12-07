//! 开机自启：当前用户的启动项，不需要管理员权限。

use std::ptr::null_mut;

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_BINARY,
    RRF_RT_REG_SZ,
};

use crate::helper::exe_path;
use crate::store;
use crate::util::wide;

const NAME: &str = "QingDianCalendar";
/// 开机启动时带上，不弹引导、不弹日历
pub const ARG: &str = "--autostart";

/// 测试实例写到别处，绝不碰真正的启动项
fn keys() -> (&'static str, &'static str) {
    if store::is_test() {
        ("Software\\QingDian\\Test\\Run", "Software\\QingDian\\Test\\Approved")
    } else {
        (
            "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
        )
    }
}

fn command() -> Option<String> {
    exe_path().map(|p| format!("\"{p}\" {ARG}"))
}

fn read(key: &str) -> Option<String> {
    let mut buffer = [0u16; 1200];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: 缓冲区大小如实传入，返回的字符串保证以 0 结尾。
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let len = buffer.iter().position(|c| *c == 0)?;
    (err == 0).then(|| String::from_utf16_lossy(&buffer[..len]))
}

/// 用户在任务管理器里禁用了启动项：首字节为奇数
fn disabled_by_user(key: &str) -> bool {
    let mut data = [0u8; 32];
    let mut size = data.len() as u32;
    // SAFETY: 缓冲区大小如实传入。
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    err == 0 && size > 0 && data[0] & 1 == 1
}

fn with_key(key: &str, f: impl FnOnce(HKEY) -> u32) -> bool {
    let mut h: HKEY = null_mut();
    // SAFETY: 打开成功才使用，用完关闭。
    unsafe {
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            0,
            null_mut(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null_mut(),
            &mut h,
            null_mut(),
        );
        if err != 0 {
            return false;
        }
        let err = f(h);
        RegCloseKey(h);
        err == 0
    }
}

fn write(key: &str, command: &str) -> bool {
    let data = wide(command);
    let bytes = size_of_val(data.as_slice()) as u32;
    // SAFETY: data 以 0 结尾，长度如实传入。
    with_key(key, |h| unsafe {
        RegSetValueExW(h, wide(NAME).as_ptr(), 0, REG_SZ, data.as_ptr().cast(), bytes)
    })
}

fn delete(key: &str) -> bool {
    // SAFETY: 名字以 0 结尾。
    with_key(key, |h| unsafe { RegDeleteValueW(h, wide(NAME).as_ptr()) })
}

pub fn enabled() -> bool {
    let (run, approved) = keys();
    read(run).is_some() && !disabled_by_user(approved)
}

pub fn set(on: bool) {
    let (run, approved) = keys();
    if on {
        if let Some(c) = command() {
            write(run, &c);
            // 之前在任务管理器里禁用过，用户现在又主动打开，去掉禁用标记
            if disabled_by_user(approved) {
                delete(approved);
            }
        }
    } else if read(run).is_some() {
        delete(run);
    }
}

/// 程序换了位置（绿色版挪了文件夹），启动项里的路径跟着改。只改已经开启的。
pub fn repair() {
    let (run, _) = keys();
    if let (Some(old), Some(new)) = (read(run), command()) {
        if old != new {
            write(run, &new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::{RegDeleteKeyW, RegDeleteTreeW, REG_BINARY};

    // 在独立的注册表路径下测试读写
    #[test]
    fn write_read_delete() {
        let key = format!("Software\\QingDian\\UnitTest{}", std::process::id());
        assert_eq!(read(&key), None);
        assert!(write(&key, "\"C:\\Program Files\\轻点\\a.exe\" --autostart"));
        assert_eq!(read(&key).unwrap(), "\"C:\\Program Files\\轻点\\a.exe\" --autostart");
        assert!(!disabled_by_user(&key));
        assert!(delete(&key));
        assert_eq!(read(&key), None);
        for (first, disabled) in [(2u8, false), (3, true), (6, false), (7, true)] {
            let data = [first, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: 长度如实传入。
            with_key(&key, |h| unsafe {
                RegSetValueExW(h, wide(NAME).as_ptr(), 0, REG_BINARY, data.as_ptr(), 12)
            });
            assert_eq!(disabled_by_user(&key), disabled, "{first}");
        }
        // SAFETY: 只删除本测试创建的键；父键为空时一并删掉（有别的内容时删除会失败，正好）。
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr());
            RegDeleteKeyW(HKEY_CURRENT_USER, wide("Software\\QingDian").as_ptr());
        }
    }

    #[test]
    fn command_is_quoted() {
        let c = command().unwrap();
        assert!(c.starts_with('"') && c.ends_with(&format!("\" {ARG}")));
    }
}
