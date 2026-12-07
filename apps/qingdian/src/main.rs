// 不弹控制台窗口
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    std::process::exit(qd_win::run());
}

#[cfg(target_os = "macos")]
fn main() {
    qd_mac::run();
}
