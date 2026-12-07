//! 打开系统设置或下载页的子进程：`qingdian.exe --open <taskbar|datetime|location|update>`。
//! 只接受固定的几个目标；下载地址从缓存里重新读取并校验，命令行传不进任意网址。

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use crate::helper::system_fn;
use crate::store;
use crate::util::wide;

pub const ARG: &str = "--open";

fn target(name: &str) -> Option<String> {
    match name {
        "taskbar" => Some("ms-settings:taskbar".to_string()),
        "datetime" => Some("ms-settings:dateandtime".to_string()),
        "location" => Some("ms-settings:privacy-location".to_string()),
        "update" => store::newer_release().map(|r| r.url),
        _ => None,
    }
}

/// 由主程序启动，不等它结束
pub fn start(name: &str) {
    crate::helper::start_detached(&format!("{ARG} {name}"));
}

pub fn run(args: &[String]) -> i32 {
    let [_, name] = args else { return 2 };
    let Some(target) = target(name) else { return 2 };
    // 测试实例只验证目标算得对，不真的打开窗口
    if store::is_test() {
        println!("{target}");
        return 0;
    }
    type ShellExecute = unsafe extern "system" fn(
        *mut c_void,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        i32,
    ) -> isize;
    const SW_SHOWNORMAL: i32 = 1;
    // SAFETY: 函数签名与文档一致，字符串在调用期间有效。返回值大于 32 表示成功。
    unsafe {
        let Some(f) = system_fn("shell32.dll", b"ShellExecuteW\0") else { return 1 };
        let execute: ShellExecute = std::mem::transmute(f);
        let (verb, target) = (wide("open"), wide(&target));
        let r = execute(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL);
        i32::from(r <= 32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_targets() {
        assert_eq!(target("taskbar").as_deref(), Some("ms-settings:taskbar"));
        assert_eq!(target("location").as_deref(), Some("ms-settings:privacy-location"));
        for bad in ["", "calc.exe", "https://evil.com", "TASKBAR"] {
            assert_eq!(target(bad), None);
        }
    }
}
