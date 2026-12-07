use super::data::{FIRST_DAY, FIRST_YEAR, LUNAR_YEARS};
use crate::Date;

const MONTHS: [&str; 12] = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
const DIGITS: [&str; 10] = ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];

/// 农历日期
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lunar {
    pub year: i32,
    /// 1–12
    pub month: u32,
    pub leap: bool,
    /// 1–30
    pub day: u32,
}

fn month_count(bits: u32) -> u32 {
    12 + u32::from(bits >> 16 != 0)
}

fn month_len(bits: u32, i: u32) -> i32 {
    29 + (bits >> i & 1) as i32
}

fn year_len(bits: u32) -> i32 {
    (0..month_count(bits)).map(|i| month_len(bits, i)).sum()
}

impl Lunar {
    /// 超出数据表范围返回 None
    pub fn from_date(date: Date) -> Option<Lunar> {
        let mut rest = date.to_days() - FIRST_DAY;
        if rest < 0 {
            return None;
        }
        for (i, &bits) in LUNAR_YEARS.iter().enumerate() {
            let len = year_len(bits);
            if rest >= len {
                rest -= len;
                continue;
            }
            let leap_month = bits >> 16;
            for m in 0..month_count(bits) {
                let len = month_len(bits, m);
                if rest >= len {
                    rest -= len;
                    continue;
                }
                // 闰月排在同名月之后，之后的月份序号都要减一
                let leap = leap_month != 0 && m == leap_month;
                let month = if leap_month != 0 && m >= leap_month { m } else { m + 1 };
                let year = FIRST_YEAR + i as i32;
                return Some(Lunar { year, month, leap, day: rest as u32 + 1 });
            }
        }
        None
    }

    /// 非闰月的农历日期对应的公历
    pub fn to_date(year: i32, month: u32, day: u32) -> Option<Date> {
        let index = usize::try_from(year - FIRST_YEAR).ok()?;
        let &bits = LUNAR_YEARS.get(index)?;
        let before: i32 = LUNAR_YEARS[..index].iter().map(|&b| year_len(b)).sum();
        let leap_month = bits >> 16;
        let i = month - 1 + u32::from(leap_month != 0 && month > leap_month);
        let months: i32 = (0..i).map(|m| month_len(bits, m)).sum();
        Some(Date::from_days(FIRST_DAY + before + months + day as i32 - 1))
    }

    /// 正、闰六、腊
    pub fn month_name(&self) -> String {
        let name = MONTHS[self.month as usize - 1];
        if self.leap {
            format!("闰{name}")
        } else {
            name.to_string()
        }
    }

    /// 初一、十五、廿三、三十
    pub fn day_name(&self) -> String {
        let digit = |n: u32| DIGITS[n as usize - 1];
        match self.day {
            d @ 1..=10 => format!("初{}", digit(d)),
            d @ 11..=19 => format!("十{}", digit(d - 10)),
            20 => "二十".to_string(),
            d @ 21..=29 => format!("廿{}", digit(d - 20)),
            _ => "三十".to_string(),
        }
    }

    /// 六月廿三
    pub fn text(&self) -> String {
        format!("{}月{}", self.month_name(), self.day_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        let l = |y, m, d| Lunar::from_date(Date::new(y, m, d)).unwrap();
        // 公认的春节、中秋、闰月
        assert_eq!(l(2026, 2, 17).text(), "正月初一");
        assert_eq!(l(2025, 1, 29).text(), "正月初一");
        assert_eq!(l(2000, 2, 5).text(), "正月初一");
        assert_eq!(l(2026, 9, 25).text(), "八月十五");
        assert_eq!(l(2025, 7, 25).text(), "闰六月初一");
        // 2033 年闰十一月，许多万年历会算错
        assert_eq!(l(2033, 12, 22).text(), "闰冬月初一");
        assert_eq!(l(2026, 2, 16).year, 2025);
    }

    #[test]
    fn to_date_is_the_inverse_for_every_non_leap_day() {
        let mut date = Date::new(1900, 1, 31);
        while let Some(l) = Lunar::from_date(date) {
            if !l.leap {
                assert_eq!(Lunar::to_date(l.year, l.month, l.day), Some(date));
            }
            date = date.add_days(1);
        }
        assert!(date > Date::new(2101, 1, 1));
    }

    #[test]
    fn out_of_range_is_none() {
        assert_eq!(Lunar::from_date(Date::new(1900, 1, 30)), None);
        assert_eq!(Lunar::from_date(Date::new(2150, 1, 1)), None);
        assert_eq!(Lunar::to_date(1899, 1, 1), None);
        assert_eq!(Lunar::to_date(2101, 1, 1), None);
    }
}
