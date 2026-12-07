//! 到点那一刻的环境：是不是全屏、是不是锁屏。

use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};

fn notification_state() -> i32 {
    let mut state = 0;
    // SAFETY: 只写入传入的变量；失败时保持 0，当作没有特殊情况。
    unsafe { SHQueryUserNotificationState(&mut state) };
    state
}

/// 全屏游戏、全屏视频或演示模式
pub fn fullscreen() -> bool {
    matches!(
        notification_state(),
        QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
    )
}

/// 锁屏、屏保，或切换到了别的用户
pub fn locked() -> bool {
    if notification_state() == QUNS_NOT_PRESENT {
        return true;
    }
    const DESKTOP_READOBJECTS: u32 = 1;
    // 锁屏时输入桌面是系统的安全桌面，普通程序打不开
    // SAFETY: 打开成功就关闭。
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return true;
        }
        CloseDesktop(desktop);
        false
    }
}
