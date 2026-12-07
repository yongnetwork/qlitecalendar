//! 短命子进程的启动与分派。播放声音、联网、打开网页都会让系统加载几十个 DLL 且不再卸载，
//! 放在子进程里做完就退出，主进程始终轻量。

use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, MAX_PATH, WAIT_OBJECT_0};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, TerminateProcess, WaitForSingleObject, PROCESS_INFORMATION,
    STARTF_FORCEOFFFEEDBACK, STARTUPINFOW,
};

use crate::util::wide;
use crate::{net, open, player};

/// 命令行是子进程任务时执行它，返回退出码；不是则返回 None，继续作为主程序启动。
pub fn dispatch(args: &[String]) -> Option<i32> {
    match args.first()?.as_str() {
        player::ARG => Some(player::Request::from_args(args).map_or(2, player::run)),
        net::ARG => Some(net::run(args)),
        net::WEATHER_ARG => Some(net::run_weather(args)),
        open::ARG => Some(open::run(args)),
        _ => None,
    }
}

pub type Function = unsafe extern "system" fn() -> isize;

/// 用到才加载系统 DLL，主程序启动时不会带上它们。name 以 0 结尾
///
/// # Safety
/// 调用者要把返回值转成正确的函数签名。
pub unsafe fn system_fn(dll: &str, name: &[u8]) -> Option<Function> {
    let module = LoadLibraryExW(wide(dll).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    if module.is_null() {
        return None;
    }
    GetProcAddress(module, name.as_ptr())
}

/// 本程序的完整路径
pub fn exe_path() -> Option<String> {
    let mut path = [0u16; MAX_PATH as usize * 4];
    // SAFETY: 缓冲区长度如实传入。
    let n = unsafe { GetModuleFileNameW(null_mut(), path.as_mut_ptr(), path.len() as u32) };
    let n = n as usize;
    (n > 0 && n < path.len()).then(|| String::from_utf16_lossy(&path[..n]))
}

/// 启动后就不管了
pub fn start_detached(args: &str) {
    let h = Helper::new();
    if h.start(args) {
        // SAFETY: 取走句柄只关闭、不终止进程。
        unsafe { CloseHandle(h.0.replace(null_mut())) };
    }
}

/// 一个子进程，同一时间只有一个在运行
pub struct Helper(Cell<HANDLE>);

impl Helper {
    pub fn new() -> Helper {
        Helper(Cell::new(null_mut()))
    }

    /// 打断还没做完的，开始新的
    pub fn start(&self, args: &str) -> bool {
        self.stop();
        let Some(exe) = exe_path() else { return false };
        let mut command = wide(&format!("\"{exe}\" {args}"));
        // SAFETY: 命令行是可写缓冲区；句柄要么保存要么关闭。
        unsafe {
            let mut si: STARTUPINFOW = zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            // 不然鼠标会变成"正在启动程序"的样子
            si.dwFlags = STARTF_FORCEOFFFEEDBACK;
            let mut pi: PROCESS_INFORMATION = zeroed();
            let (exe, command) = (wide(&exe), command.as_mut_ptr());
            let ok = CreateProcessW(
                exe.as_ptr(),
                command,
                null(),
                null(),
                0,
                0,
                null(),
                null(),
                &si,
                &mut pi,
            );
            if ok == 0 {
                return false;
            }
            CloseHandle(pi.hThread);
            self.0.set(pi.hProcess);
            true
        }
    }

    /// 供消息循环等待；没有在运行时为空
    pub fn handle(&self) -> Option<HANDLE> {
        Some(self.0.get()).filter(|h| !h.is_null())
    }

    /// 已经结束就取走退出码
    pub fn finished(&self) -> Option<u32> {
        let h = self.handle()?;
        // SAFETY: 句柄有效；结束后关闭，只关一次。
        unsafe {
            if WaitForSingleObject(h, 0) != WAIT_OBJECT_0 {
                return None;
            }
            let mut code = 1;
            GetExitCodeProcess(h, &mut code);
            CloseHandle(self.0.replace(null_mut()));
            Some(code)
        }
    }

    pub fn stop(&self) {
        let old = self.0.replace(null_mut());
        if !old.is_null() {
            // SAFETY: 句柄由 start 保存，只在这里用一次；已退出的进程不受影响。
            unsafe {
                TerminateProcess(old, 0);
                CloseHandle(old);
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.stop();
    }
}
