//! 什么时候联网：每天一次，时间随机错开；失败了逐步拉长间隔。纯计算，不碰网络。

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

/// 下一次联网的 UTC 毫秒。r 是 0.0–1.0 的随机数
#[derive(Debug)]
pub struct Plan {
    due: i64,
    failures: u32,
}

impl Plan {
    /// 不联网（测试实例）
    pub fn never() -> Plan {
        Plan { due: i64::MAX, failures: 0 }
    }

    /// 启动时：一天内联过网就等到满一天，否则过半分钟到两分钟再联（开机时别抢资源）
    pub fn at_start(now: i64, last: Option<i64>, r: f64) -> Plan {
        let soon = now + MINUTE / 2 + (r * 1.5 * MINUTE as f64) as i64;
        // 系统时间往回拨过，记录的时间在未来，不可信
        let next = last.filter(|l| *l <= now).map(|l| l + spread(r));
        Plan { due: next.map_or(soon, |n| n.max(soon)), failures: 0 }
    }

    pub fn due(&self) -> i64 {
        self.due
    }

    pub fn is_due(&self, now: i64) -> bool {
        now >= self.due
    }

    /// 时钟被往回拨了很多，原定时间变得遥远，改成从现在算起
    pub fn clock_moved(&mut self, now: i64) {
        if self.due != i64::MAX && self.due - now > 25 * HOUR {
            self.due = now + HOUR;
        }
    }

    pub fn finished(&mut self, now: i64, ok: bool, r: f64) {
        if ok {
            self.failures = 0;
            self.due = now + spread(r);
        } else {
            // 1、2、4、8、16 小时，再往后每 16 小时
            let hours = 1 << self.failures.min(4);
            self.failures += 1;
            self.due = now + hours * HOUR + (r * 10.0 * MINUTE as f64) as i64;
        }
    }
}

/// 天气什么时候该更新
#[derive(Debug, Default)]
pub struct WeatherPlan {
    /// 上次尝试，不论成败
    tried: Option<i64>,
}

impl WeatherPlan {
    /// 打开日历时：数据超过半小时就更新，两分钟内不重复尝试
    const FRESH: i64 = 30 * MINUTE;
    const RETRY: i64 = 2 * MINUTE;
    /// 任务栏上一直显示天气时：每小时更新，失败后十分钟再试
    const HOURLY: i64 = HOUR;
    const HOURLY_RETRY: i64 = 10 * MINUTE;

    pub fn tried(&mut self, now: i64) {
        self.tried = Some(now);
    }

    /// 换了城市：马上就能再查
    pub fn reset(&mut self) {
        self.tried = None;
    }

    fn since_try(&self, now: i64) -> i64 {
        // 时钟往回拨过，差值为负，当作很久以前
        self.tried.map(|t| now - t).filter(|d| *d >= 0).unwrap_or(i64::MAX)
    }

    pub fn wanted_on_open(&self, now: i64, fetched: Option<i64>) -> bool {
        let stale = !fetched.is_some_and(|f| (0..Self::FRESH).contains(&(now - f)));
        stale && self.since_try(now) >= Self::RETRY
    }

    /// 任务栏显示天气时，下一次更新的 UTC 毫秒
    pub fn next_hourly(&self, now: i64, fetched: Option<i64>) -> i64 {
        let by_data = fetched.filter(|f| *f <= now).map_or(now, |f| f + Self::HOURLY);
        let by_try = self.tried.filter(|t| *t <= now).map_or(now, |t| t + Self::HOURLY_RETRY);
        by_data.max(by_try)
    }
}

/// 20 到 24 小时之后：所有用户的请求不会挤在同一时刻
fn spread(r: f64) -> i64 {
    20 * HOUR + (r * 4.0 * HOUR as f64) as i64
}

/// 0.0–1.0 的随机数，只用来错开时间
pub fn random() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let n = std::collections::hash_map::RandomState::new().build_hasher().finish();
    (n >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000 * HOUR;

    #[test]
    fn first_run_waits_a_moment() {
        for r in [0.0, 0.5, 1.0] {
            let p = Plan::at_start(NOW, None, r);
            assert!((30_000..=120_000).contains(&(p.due() - NOW)));
            assert!(!p.is_due(NOW) && p.is_due(NOW + 2 * MINUTE));
        }
    }

    #[test]
    fn restarting_often_does_not_fetch_often() {
        let p = Plan::at_start(NOW, Some(NOW - HOUR), 0.0);
        assert_eq!(p.due(), NOW + 19 * HOUR);
        let p = Plan::at_start(NOW, Some(NOW - 30 * HOUR), 0.0);
        assert_eq!(p.due(), NOW + MINUTE / 2);
        // 记录的时间在未来：不可信，尽快联一次
        let p = Plan::at_start(NOW, Some(NOW + 999 * HOUR), 0.0);
        assert_eq!(p.due(), NOW + MINUTE / 2);
    }

    #[test]
    fn failures_back_off_and_success_resets() {
        let mut p = Plan::at_start(NOW, None, 0.0);
        let mut waits = Vec::new();
        for _ in 0..7 {
            p.finished(NOW, false, 0.0);
            waits.push((p.due() - NOW) / HOUR);
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 16, 16]);
        p.finished(NOW, true, 1.0);
        assert_eq!(p.due(), NOW + 24 * HOUR);
        p.finished(NOW, false, 0.0);
        assert_eq!(p.due(), NOW + HOUR);
        // 一直失败也不会溢出
        (0..1000).for_each(|_| p.finished(NOW, false, 1.0));
    }

    #[test]
    fn clock_set_back_does_not_postpone_forever() {
        let mut p = Plan::at_start(NOW, Some(NOW), 0.0);
        p.clock_moved(NOW - 500 * HOUR);
        assert_eq!(p.due(), NOW - 499 * HOUR);
        let mut n = Plan::never();
        n.clock_moved(NOW);
        assert_eq!(n.due(), i64::MAX);
    }

    #[test]
    fn weather_is_fetched_only_when_useful() {
        let mut p = WeatherPlan::default();
        assert!(p.wanted_on_open(NOW, None));
        p.tried(NOW);
        assert!(!p.wanted_on_open(NOW + MINUTE, None), "刚试过");
        assert!(p.wanted_on_open(NOW + 2 * MINUTE, None));
        let got = Some(NOW);
        assert!(!p.wanted_on_open(NOW + 29 * MINUTE, got), "还新鲜");
        assert!(p.wanted_on_open(NOW + 30 * MINUTE, got));
        // 时钟往回拨：数据时间在未来，重新查
        assert!(p.wanted_on_open(NOW - HOUR, got));
        p.reset();
        assert!(p.wanted_on_open(NOW, None));
    }

    #[test]
    fn hourly_weather_never_spins() {
        let mut p = WeatherPlan::default();
        assert_eq!(p.next_hourly(NOW, None), NOW);
        p.tried(NOW);
        assert_eq!(p.next_hourly(NOW, None), NOW + 10 * MINUTE, "失败后隔一会儿再试");
        assert_eq!(p.next_hourly(NOW, Some(NOW)), NOW + HOUR);
        // 时钟往回拨，也不会约到很久以后
        assert!(p.next_hourly(NOW - 100 * HOUR, Some(NOW)) <= NOW - 100 * HOUR);
    }

    #[test]
    fn random_is_in_range() {
        for _ in 0..1000 {
            assert!((0.0..1.0).contains(&random()));
        }
    }
}
