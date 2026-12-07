//! 距下一个节气、下几个节日还有几天。

use super::{term, Holidays, Lunar};
use crate::Date;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermCountdown {
    pub name: &'static str,
    /// 12月7日
    pub date: String,
    pub days: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HolidayCountdown {
    pub name: &'static str,
    /// 1月1日-1月3日 放假3天 / 10月1日 · 放假安排待公布
    pub text: String,
    pub days: i32,
}

type Rule = (&'static str, fn(i32) -> Option<Date>);

const RULES: [Rule; 8] = [
    ("元旦", |y| Some(Date::new(y, 1, 1))),
    (NEW_YEAR_EVE, |y| Lunar::to_date(y, 1, 1).map(|d| d.add_days(-1))),
    ("春节", |y| Lunar::to_date(y, 1, 1)),
    ("清明节", term::qingming),
    ("劳动节", |y| Some(Date::new(y, 5, 1))),
    ("端午节", |y| Lunar::to_date(y, 5, 5)),
    ("中秋节", |y| Lunar::to_date(y, 8, 15)),
    ("国庆节", |y| Some(Date::new(y, 10, 1))),
];

/// 除夕的放假安排算在春节里，只显示日期和农历
const NEW_YEAR_EVE: &str = "除夕";

fn month_day(d: Date) -> String {
    format!("{}月{}日", d.month, d.day)
}

/// 下一个节气（从明天算起，今天是节气时给出再下一个）
pub fn next_term(today: Date) -> Option<TermCountdown> {
    let (name, date) = term::next(today)?;
    Some(TermCountdown { name, date: month_day(date), days: date.to_days() - today.to_days() })
}

fn describe(name: &str, date: Date, holidays: &Holidays) -> String {
    if name == NEW_YEAR_EVE {
        let lunar = Lunar::from_date(date).map(|l| l.text()).unwrap_or_default();
        return format!("{} · 农历{lunar}", month_day(date));
    }
    match holidays.span(date) {
        None => format!("{} · 放假安排待公布", month_day(date)),
        Some((first, last, _)) if first == last => format!("{} 放假1天", month_day(first)),
        Some((first, last, n)) => {
            format!("{}-{} 放假{n}天", month_day(first), month_day(last))
        }
    }
}

/// 今天起最近的几个节日（含当天）
pub fn upcoming_holidays(today: Date, holidays: &Holidays, count: usize) -> Vec<HolidayCountdown> {
    let mut list: Vec<(i32, &'static str, Date)> = [today.year, today.year + 1]
        .into_iter()
        .flat_map(|y| RULES.iter().filter_map(move |(name, date)| Some((*name, date(y)?))))
        .map(|(name, date)| (date.to_days() - today.to_days(), name, date))
        .filter(|x| x.0 >= 0)
        .collect();
    // 稳定排序：中秋与国庆同一天时保持规则里的先后
    list.sort_by_key(|x| x.0);
    list.into_iter()
        .take(count)
        .map(|(days, name, date)| HolidayCountdown {
            name,
            text: describe(name, date, holidays),
            days,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_the_end_of_the_table_does_not_crash() {
        for date in [Date::new(2100, 12, 31), Date::new(2101, 12, 31), Date::new(2500, 1, 1)] {
            let _ = next_term(date);
            let _ = upcoming_holidays(date, &Holidays::default(), 3);
        }
    }

    #[test]
    fn today_counts_as_zero() {
        let list = upcoming_holidays(Date::new(2026, 10, 1), &Holidays::default(), 1);
        assert_eq!((list[0].name, list[0].days), ("国庆节", 0));
    }
}
