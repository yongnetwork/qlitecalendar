//! 现在的时间，以及唤醒主循环的定时器。

use std::mem::zeroed;
use std::ptr::{null, null_mut};

use qd_core::chime::LocalTime;
use qd_core::Date;
use qd_ui::Clock;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, SYSTEMTIME};
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GetSystemTimeAsFileTime, GetTickCount64,
};
use windows_sys::Win32::System::Threading::{CreateWaitableTimerW, SetWaitableTimer};
use windows_sys::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};

/// FILETIME 的单位是 100 纳秒
const SECOND: i64 = 10_000_000;
const TICKS_PER_MS: i64 = SECOND / 1000;

/// 同一时刻的日期、时间，以及距下一秒的毫秒数
pub fn local_now() -> (Date, Clock, u32) {
    // SAFETY: 只写入传入的结构体。
    let st = unsafe {
        let mut st: SYSTEMTIME = zeroed();
        GetLocalTime(&mut st);
        st
    };
    let date = Date::new(i32::from(st.wYear), u32::from(st.wMonth), u32::from(st.wDay));
    let clock = Clock {
        hour: u32::from(st.wHour),
        minute: u32::from(st.wMinute),
        second: u32::from(st.wSecond),
    };
    (date, clock, 1000 - u32::from(st.wMilliseconds).min(999))
}

pub fn today() -> Date {
    local_now().0
}

fn ticks(ft: FILETIME) -> i64 {
    i64::from(ft.dwHighDateTime) << 32 | i64::from(ft.dwLowDateTime)
}

fn now() -> i64 {
    // SAFETY: 只写入传入的结构体。
    unsafe {
        let mut ft: FILETIME = zeroed();
        GetSystemTimeAsFileTime(&mut ft);
        ticks(ft)
    }
}

/// 本地 date 的零点对应的 UTC 时刻
fn midnight(date: Date) -> Option<i64> {
    // SAFETY: 指针都指向本函数的局部变量。
    unsafe {
        let mut local: SYSTEMTIME = zeroed();
        local.wYear = date.year as u16;
        local.wMonth = date.month as u16;
        local.wDay = date.day as u16;
        let mut utc: SYSTEMTIME = zeroed();
        let mut ft: FILETIME = zeroed();
        let ok = TzSpecificLocalTimeToSystemTime(null(), &local, &mut utc) != 0
            && SystemTimeToFileTime(&utc, &mut ft) != 0;
        ok.then(|| ticks(ft))
    }
}

/// UTC 毫秒、开机以来的毫秒、本地时间。给报时调度用
pub fn instant() -> (i64, u64, LocalTime) {
    let (date, c, to_next_second) = local_now();
    let seconds = (c.hour * 60 + c.minute) * 60 + c.second;
    let ms = seconds * 1000 + (1000 - to_next_second);
    // SAFETY: 无参数，不会失败。
    let mono = unsafe { GetTickCount64() };
    (now() / TICKS_PER_MS, mono, LocalTime { date, ms })
}

/// 下次该醒来的时刻。个别时区零点正好是夏令时切换，算出来可能不准，
/// 所以至少等 1 秒（避免空转）、最多等 25 小时，醒来后重新核对日期。
fn next_wake(today: Date, now: i64) -> i64 {
    let due = midnight(today.add_days(1)).unwrap_or(now + 3600 * SECOND);
    due.clamp(now + SECOND, now + 25 * 3600 * SECOND)
}

/// 系统的可等待定时器，用绝对时间：睡眠唤醒、改系统时间都由系统处理。
pub struct Timer(HANDLE);

impl Timer {
    pub fn new() -> Option<Timer> {
        // SAFETY: 匿名的自动重置定时器。
        let h = unsafe { CreateWaitableTimerW(null(), 0, null()) };
        (!h.is_null()).then_some(Timer(h))
    }

    pub fn handle(&self) -> HANDLE {
        self.0
    }

    /// 定到下一个零点；extra 是另外要醒来的 UTC 毫秒（报时），取较早的
    pub fn arm_for(&self, today: Date, extra: Option<i64>) {
        let midnight = next_wake(today, now());
        let due = extra.map_or(midnight, |ms| midnight.min(ms * TICKS_PER_MS));
        self.arm(due);
    }

    fn arm(&self, due: i64) {
        // SAFETY: 句柄有效；正值表示绝对 UTC 时间；不唤醒睡眠中的电脑。
        unsafe { SetWaitableTimer(self.0, &due, 0, None, null_mut(), 0) };
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: 句柄只关闭一次。
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    #[test]
    fn midnights_are_about_a_day_apart() {
        let t = today();
        let gap = midnight(t.add_days(1)).unwrap() - midnight(t).unwrap();
        assert!((23 * 3600 * SECOND..=25 * 3600 * SECOND).contains(&gap));
        let n = now();
        assert!(midnight(t).unwrap() <= n && n < midnight(t.add_days(1)).unwrap());
    }

    #[test]
    fn next_wake_never_spins() {
        let n = now();
        // 日期已过期（刚过零点还没刷新）也至少等 1 秒
        assert_eq!(next_wake(today().add_days(-5), n), n + SECOND);
        assert_eq!(next_wake(today().add_days(5), n), n + 25 * 3600 * SECOND);
    }

    #[test]
    fn instant_is_consistent() {
        let (utc, mono, local) = instant();
        assert!((utc - now() / TICKS_PER_MS).abs() < 1000 && mono > 0);
        assert!(local.ms < 24 * 3600 * 1000);
        // 本地时间与 UTC 只差整数分钟的时区
        let wall = i64::from(local.date.to_days()) * 86_400_000 + i64::from(local.ms);
        let unix = utc - 11_644_473_600_000;
        let offset = (wall - unix).rem_euclid(60_000);
        assert!(!(1000..=59_000).contains(&offset), "{offset}");
    }

    #[test]
    fn earlier_of_midnight_and_chime_wins() {
        let timer = Timer::new().unwrap();
        timer.arm_for(today().add_days(3), Some(now() / TICKS_PER_MS + 300));
        // SAFETY: 句柄有效。
        unsafe { assert_eq!(WaitForSingleObject(timer.handle(), 3000), WAIT_OBJECT_0) };
    }

    #[test]
    fn timer_fires_at_absolute_time() {
        let timer = Timer::new().unwrap();
        timer.arm(now() + SECOND / 2);
        // SAFETY: 句柄有效。
        unsafe {
            assert_eq!(WaitForSingleObject(timer.handle(), 100), WAIT_TIMEOUT);
            assert_eq!(WaitForSingleObject(timer.handle(), 3000), WAIT_OBJECT_0);
            // 自动重置，不会连续触发
            assert_eq!(WaitForSingleObject(timer.handle(), 50), WAIT_TIMEOUT);
        }
    }
}
