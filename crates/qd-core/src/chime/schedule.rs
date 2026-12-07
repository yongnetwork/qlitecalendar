//! 下一次什么时候醒，醒来后算不算到点。

use crate::Date;

const MINUTE: u32 = 60_000;
const DAY: u32 = 24 * 60 * MINUTE;
/// 过点超过这么久就不补报（睡眠唤醒、系统时间往前跳）
const MAX_LATE: u32 = 2 * MINUTE;
/// 系统时钟的读数有十几毫秒的误差，稍早一点也算到点
const EARLY: u32 = 100;
/// 同一个点在这么久之内不报第二次（对时把时钟往回拨了一点）
const REPEAT_GUARD: u64 = 10 * MINUTE as u64;

/// 本地时间，精确到毫秒
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub date: Date,
    /// 当天的第几毫秒
    pub ms: u32,
}

/// 一个整点或半点
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub date: Date,
    pub hour: u32,
    pub minute: u32,
}

fn step(half_hour: bool) -> u32 {
    (if half_hour { 30 } else { 60 }) * MINUTE
}

/// 距下一个点还有多少毫秒。正在点上、或只差一点点（已算到点）时指再下一个，
/// 否则提前醒来后会又约到同一个点，来回空转
fn until_next(now: LocalTime, half_hour: bool) -> u32 {
    let step = step(half_hour);
    step - (now.ms + EARLY) % step + EARLY
}

/// 此刻是不是刚到点
fn slot_at(now: LocalTime, half_hour: bool) -> Option<Slot> {
    let ms = now.ms + EARLY;
    let step = step(half_hour);
    if ms % step > MAX_LATE + EARLY {
        return None;
    }
    let date = if ms >= DAY { now.date.add_days(1) } else { now.date };
    let minutes = ms % DAY / step * (step / MINUTE);
    Some(Slot { date, hour: minutes / 60, minute: minutes % 60 })
}

/// 时间由调用者传入：utc 是会被改动的系统时间，mono 是开机以来的毫秒数，不受改时间影响。
#[derive(Debug, Default)]
pub struct Scheduler {
    due: Option<i64>,
    last: Option<(Slot, u64)>,
}

impl Scheduler {
    /// 定时器响了、改了时间、睡眠唤醒都调用它。真的刚到点才返回，且同一个点只返回一次。
    pub fn wake(&mut self, utc: i64, mono: u64, now: LocalTime, half_hour: bool) -> Option<Slot> {
        // 没到约定的时刻：可能只是零点换日，或时钟被往回拨
        if self.due.is_none_or(|due| utc + i64::from(EARLY) < due) {
            return None;
        }
        self.due = None;
        let slot = slot_at(now, half_hour)?;
        let repeated = |&(s, at): &(Slot, u64)| s == slot && mono.saturating_sub(at) < REPEAT_GUARD;
        if self.last.as_ref().is_some_and(repeated) {
            return None;
        }
        self.last = Some((slot, mono));
        Some(slot)
    }

    /// 约定下一次醒来的 UTC 毫秒。关闭报时返回 None
    pub fn arm(&mut self, utc: i64, now: LocalTime, enabled: bool, half_hour: bool) -> Option<i64> {
        self.due = enabled.then(|| utc + i64::from(until_next(now, half_hour)));
        self.due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u32 = 60 * MINUTE;
    const D: Date = Date { year: 2026, month: 11, day: 30 };

    fn at(h: u32, m: u32, ms: u32) -> LocalTime {
        LocalTime { date: D, ms: h * HOUR + m * MINUTE + ms }
    }

    fn slot(hour: u32, minute: u32) -> Slot {
        Slot { date: D, hour, minute }
    }

    /// 一台假电脑：UTC 与本地相差 8 小时，可以睡眠、改时间
    struct Pc {
        utc: i64,
        mono: u64,
        s: Scheduler,
        half: bool,
        heard: Vec<(Slot, i64)>,
    }

    impl Pc {
        fn new(h: u32, m: u32, half: bool) -> Pc {
            let utc = i64::from(D.to_days()) * i64::from(DAY) + i64::from(at(h, m, 0).ms);
            let mut pc = Pc {
                utc: utc - 8 * 3_600_000,
                mono: 0,
                s: Scheduler::default(),
                half,
                heard: vec![],
            };
            pc.s.arm(pc.utc, pc.local(), true, half);
            pc
        }

        fn local(&self) -> LocalTime {
            let l = self.utc + 8 * 3_600_000;
            let day = l.div_euclid(i64::from(DAY));
            LocalTime { date: Date::from_days(day as i32), ms: l.rem_euclid(i64::from(DAY)) as u32 }
        }

        fn on_wake(&mut self) {
            if let Some(s) = self.s.wake(self.utc, self.mono, self.local(), self.half) {
                self.heard.push((s, self.utc));
            }
            self.s.arm(self.utc, self.local(), true, self.half);
        }

        /// 正常走 ms 毫秒，定时器有 jitter 毫秒的误差
        fn run(&mut self, ms: i64, jitter: i64) {
            let end = self.utc + ms;
            while let Some(due) = self.s.due.filter(|&d| d + jitter <= end) {
                let t = (due + jitter).max(self.utc);
                self.mono += (t - self.utc) as u64;
                self.utc = t;
                self.on_wake();
            }
            self.mono += (end - self.utc) as u64;
            self.utc = end;
        }

        fn hours(&self) -> Vec<(u32, u32)> {
            self.heard.iter().map(|(s, _)| (s.hour, s.minute)).collect()
        }
    }

    #[test]
    fn a_whole_day_every_hour_once() {
        for jitter in [0, 1, 15, 800] {
            let mut pc = Pc::new(0, 0, false);
            pc.run(i64::from(DAY), jitter);
            let want: Vec<_> = (1..24).map(|h| (h, 0)).collect();
            assert_eq!(pc.hours()[..23], want);
        }
    }

    // 时钟读数比实际略早：只报一次，而且归到正确的点
    #[test]
    fn early_clock_reading_is_not_reported_twice() {
        for early in [1, 15, 99] {
            let mut pc = Pc::new(9, 0, true);
            pc.run(6 * i64::from(HOUR), -early);
            let want: Vec<_> = (1..=12).map(|i| (9 + i / 2, i % 2 * 30)).collect();
            assert_eq!(pc.hours(), want);
        }
    }

    #[test]
    fn midnight_belongs_to_the_new_day() {
        let next = D.add_days(1);
        let want = Some(Slot { date: next, hour: 0, minute: 0 });
        assert_eq!(slot_at(at(23, 59, MINUTE - 50), false), want);
        assert_eq!(slot_at(LocalTime { date: next, ms: 0 }, false), want);
    }

    #[test]
    fn half_hours() {
        let mut pc = Pc::new(9, 10, true);
        pc.run(i64::from(2 * HOUR), 0);
        assert_eq!(pc.hours(), [(9, 30), (10, 0), (10, 30), (11, 0)]);
    }

    #[test]
    fn waking_from_sleep_does_not_catch_up() {
        let mut pc = Pc::new(9, 50, false);
        // 睡了 3 小时，13:00 过 20 分才醒
        pc.utc += i64::from(3 * HOUR + 30 * MINUTE);
        pc.mono += u64::from(3 * HOUR + 30 * MINUTE);
        pc.on_wake();
        assert!(pc.heard.is_empty());
        pc.run(i64::from(HOUR), 0);
        assert_eq!(pc.hours(), [(14, 0)]);
    }

    #[test]
    fn slightly_late_wake_still_chimes() {
        let mut pc = Pc::new(9, 50, false);
        pc.utc += i64::from(10 * MINUTE + 90_000);
        pc.on_wake();
        assert_eq!(pc.hours(), [(10, 0)]);
        assert_eq!(slot_at(at(10, 2, 0), false), Some(slot(10, 0)));
        assert_eq!(slot_at(at(10, 2, 1), false), None);
    }

    #[test]
    fn small_clock_corrections() {
        // 报完 10 点，对时把时钟拨回 9:59:58，再次走到 10 点不重复
        let mut pc = Pc::new(9, 59, false);
        pc.run(i64::from(MINUTE) + 500, 0);
        pc.utc -= 2500;
        pc.on_wake();
        pc.run(10_000, 0);
        assert_eq!(pc.hours(), [(10, 0)]);
        // 9:59:59 时对时拨快 2 秒越过整点：照样报
        let mut pc = Pc::new(9, 59, false);
        pc.run(59_000, 0);
        pc.utc += 2000;
        pc.on_wake();
        assert_eq!(pc.hours(), [(10, 0)]);
    }

    #[test]
    fn user_moves_the_clock() {
        // 往前拨 5 小时：不补报，从新时间继续
        let mut pc = Pc::new(9, 10, false);
        pc.utc += i64::from(5 * HOUR);
        pc.on_wake();
        pc.run(i64::from(HOUR), 0);
        assert_eq!(pc.hours(), [(15, 0)]);
        // 往回拨 3 小时：重新走过的点再报一次（隔得久，不算重复）
        let mut pc = Pc::new(9, 50, false);
        pc.run(i64::from(20 * MINUTE), 0);
        pc.utc -= i64::from(3 * HOUR);
        pc.on_wake();
        pc.run(i64::from(3 * HOUR), 0);
        assert_eq!(pc.hours(), [(10, 0), (8, 0), (9, 0), (10, 0)]);
    }

    #[test]
    fn enabling_just_after_the_hour_stays_silent() {
        let mut s = Scheduler::default();
        assert_eq!(s.wake(0, 0, at(10, 0, 500), false), None);
        assert_eq!(s.arm(0, at(10, 0, 500), false, false), None);
        assert_eq!(s.arm(0, at(10, 0, 500), true, false), Some(i64::from(HOUR) - 500));
    }

    #[test]
    fn exactly_on_the_hour_arms_the_next_one() {
        assert_eq!(until_next(at(10, 0, 0), false), HOUR);
        assert_eq!(until_next(at(23, 59, MINUTE - 1), false), HOUR + 1);
        assert_eq!(until_next(at(23, 59, MINUTE - 101), false), 101);
    }
}
