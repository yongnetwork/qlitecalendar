//! 公历日期。只做日历需要的运算，不涉及时区。

const WEEKDAYS: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];

/// 年在前、月日在后，派生的比较顺序就是时间先后。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 => 28 + u32::from(is_leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Date {
        debug_assert!((1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day));
        Date { year, month, day }
    }

    /// 距 1970-01-01 的天数（Howard Hinnant 的 days_from_civil 算法）
    pub fn to_days(self) -> i32 {
        let y = if self.month <= 2 { self.year - 1 } else { self.year };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let mp = (self.month as i32 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + self.day as i32 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(days: i32) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = yoe + era * 400 + i32::from(month <= 2);
        Date { year, month, day }
    }

    pub fn add_days(self, n: i32) -> Date {
        Date::from_days(self.to_days() + n)
    }

    /// 0 = 星期日
    pub fn weekday(self) -> u32 {
        (self.to_days() + 4).rem_euclid(7) as u32
    }

    pub fn weekday_name(self) -> &'static str {
        WEEKDAYS[self.weekday() as usize]
    }

    /// 2026年11月30日 星期一
    pub fn long_text(self) -> String {
        format!("{}年{}月{}日 星期{}", self.year, self.month, self.day, self.weekday_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_weekdays() {
        assert_eq!(Date::new(1970, 1, 1).weekday(), 4);
        assert_eq!(Date::new(2000, 2, 29).weekday(), 2);
        assert_eq!(Date::new(2026, 11, 30).long_text(), "2026年11月30日 星期一");
    }

    // 1900–2100 逐日走一遍：序号连续、能还原、星期递增、每月天数正确
    #[test]
    fn every_day_round_trips() {
        let mut days = Date::new(1900, 1, 1).to_days();
        let mut weekday = 1; // 1900-01-01 是星期一
        for y in 1900..=2100 {
            for m in 1..=12 {
                for d in 1..=days_in_month(y, m) {
                    let date = Date::new(y, m, d);
                    assert_eq!(date.to_days(), days);
                    assert_eq!(Date::from_days(days), date);
                    assert_eq!(date.weekday(), weekday);
                    days += 1;
                    weekday = (weekday + 1) % 7;
                }
            }
        }
        assert_eq!(days - 1, Date::new(2100, 12, 31).to_days());
    }

    #[test]
    fn add_days_crosses_boundaries() {
        assert_eq!(Date::new(2026, 12, 31).add_days(1), Date::new(2027, 1, 1));
        assert_eq!(Date::new(2028, 3, 1).add_days(-1), Date::new(2028, 2, 29));
        assert_eq!(Date::new(2100, 2, 28).add_days(1), Date::new(2100, 3, 1));
    }
}
