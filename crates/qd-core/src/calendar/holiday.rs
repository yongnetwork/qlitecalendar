//! 放假、调休。内置数据来自小程序；后端下发的某一年安排会整年替换内置的。

use std::borrow::Cow;

use super::data::{HOLIDAYS, HOLIDAY_NAMES};
use crate::Date;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holiday {
    pub date: Date,
    pub name: Cow<'static, str>,
    /// true 是调休上班
    pub work: bool,
    /// 属于哪个节日（节日当天）。元旦假期常从上一年 12 月底开始，归属年份以这个为准
    pub target: Date,
}

/// 2000-01-01 距 1970-01-01 的天数
const EPOCH: i32 = 10_957;

fn decode(&(day, flags, offset): &(u16, u8, i8)) -> Holiday {
    let days = EPOCH + i32::from(day);
    Holiday {
        date: Date::from_days(days),
        name: Cow::Borrowed(HOLIDAY_NAMES[usize::from(flags & 0x7F)]),
        work: flags & 0x80 != 0,
        target: Date::from_days(days + i32::from(offset)),
    }
}

fn builtin(date: Date) -> Option<Holiday> {
    let day = u16::try_from(date.to_days() - EPOCH).ok()?;
    HOLIDAYS.binary_search_by_key(&day, |h| h.0).ok().map(|i| decode(&HOLIDAYS[i]))
}

#[derive(Default)]
pub struct Holidays {
    /// (归属年份, 这一年的全部安排)
    overrides: Vec<(i32, Vec<Holiday>)>,
}

impl Holidays {
    /// 用后端下发的数据替换某一年的安排。归属年份不符的条目丢弃，空列表不替换。
    pub fn replace_year(&mut self, year: i32, mut list: Vec<Holiday>) {
        list.retain(|h| h.target.year == year);
        if list.is_empty() {
            return;
        }
        self.overrides.retain(|o| o.0 != year);
        self.overrides.push((year, list));
    }

    fn overridden(&self, year: i32) -> Option<&[Holiday]> {
        self.overrides.iter().find(|o| o.0 == year).map(|o| o.1.as_slice())
    }

    pub fn get(&self, date: Date) -> Option<Holiday> {
        let found = self.overrides.iter().flat_map(|o| &o.1).find(|h| h.date == date).cloned();
        found.or_else(|| builtin(date).filter(|h| self.overridden(h.target.year).is_none()))
    }

    /// 某个节日的放假首日、末日、天数；安排未公布返回 None
    pub fn span(&self, target: Date) -> Option<(Date, Date, usize)> {
        let mut days: Vec<Date> = match self.overridden(target.year) {
            Some(list) => {
                list.iter().filter(|h| !h.work && h.target == target).map(|h| h.date).collect()
            }
            None => HOLIDAYS
                .iter()
                .map(decode)
                .filter(|h| !h.work && h.target == target)
                .map(|h| h.date)
                .collect(),
        };
        days.sort();
        days.dedup();
        Some((*days.first()?, *days.last()?, days.len()))
    }

    /// 要不要上班：调休优先，其次看周末。整点报时"仅工作日"会用到
    pub fn is_workday(&self, date: Date) -> bool {
        match self.get(date) {
            Some(h) => h.work,
            None => !matches!(date.weekday(), 0 | 6),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day)
    }

    fn holiday(date: Date, work: bool, target: Date) -> Holiday {
        Holiday { date, name: Cow::Borrowed("测试"), work, target }
    }

    #[test]
    fn builtin_is_sorted_so_binary_search_works() {
        assert!(HOLIDAYS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(Date::new(2000, 1, 1).to_days(), EPOCH);
    }

    #[test]
    fn workdays() {
        let h = Holidays::default();
        assert!(!h.is_workday(d(2026, 10, 1)));
        // 2026 年国庆后的调休上班日是周六
        assert!(h.is_workday(d(2026, 10, 10)) && d(2026, 10, 10).weekday() == 6);
        assert!(!h.is_workday(d(2026, 11, 28)));
        assert!(h.is_workday(d(2026, 11, 30)));
    }

    #[test]
    fn override_replaces_the_whole_plan_year() {
        let mut h = Holidays::default();
        let eve = d(2023, 12, 30);
        assert!(h.get(eve).is_some(), "2024 元旦假期从 2023-12-30 开始");
        let ny = d(2024, 1, 1);
        h.replace_year(2024, vec![holiday(ny, false, ny), holiday(d(2024, 1, 6), true, ny)]);
        // 属于 2024 年安排的 2023-12-30 一并失效，2023 年自己的不受影响
        assert_eq!(h.get(eve), None);
        assert!(h.get(d(2023, 10, 1)).is_some());
        assert_eq!(h.get(d(2024, 2, 10)), None);
        assert_eq!(h.span(ny), Some((ny, ny, 1)));
        assert!(h.is_workday(d(2024, 1, 6)));
    }

    #[test]
    fn bad_override_is_ignored() {
        let mut h = Holidays::default();
        let other = d(2025, 1, 1);
        h.replace_year(2026, vec![]);
        h.replace_year(2026, vec![holiday(other, false, other)]);
        assert!(h.get(d(2026, 10, 1)).is_some());
    }

    #[test]
    fn unannounced_year_has_no_span() {
        assert_eq!(Holidays::default().span(d(2040, 10, 1)), None);
    }

    #[test]
    fn far_dates_do_not_overflow() {
        let h = Holidays::default();
        assert_eq!(h.get(d(1901, 1, 1)), None);
        assert_eq!(h.get(d(9999, 12, 31)), None);
    }
}
