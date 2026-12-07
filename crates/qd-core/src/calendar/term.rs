//! 二十四节气，精确到日。

use super::data::{FIRST_YEAR, TERM_BASE, TERM_OFFSETS};
use crate::Date;

const NAMES: [&str; 24] = [
    "小寒", "大寒", "立春", "雨水", "惊蛰", "春分", "清明", "谷雨", "立夏", "小满", "芒种", "夏至",
    "小暑", "大暑", "立秋", "处暑", "白露", "秋分", "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
];

/// 某年第 k 个节气（0 = 小寒）的日期。k 可以越过年界。
fn date_of(year: i32, k: i32) -> Option<Date> {
    let year = year + k.div_euclid(24);
    let k = k.rem_euclid(24) as usize;
    let offsets = TERM_OFFSETS.get(usize::try_from(year - FIRST_YEAR).ok()?)?;
    let day = u32::from(TERM_BASE[k]) + (offsets >> (k * 2) & 3) as u32;
    Some(Date::new(year, k as u32 / 2 + 1, day))
}

/// 当天或之前最近的节气序号，相对 date.year。每月固定两个，所以最多看三个。
fn index_at(date: Date) -> Option<i32> {
    let last = date.month as i32 * 2 - 1;
    for k in [last, last - 1] {
        if date_of(date.year, k)? <= date {
            return Some(k);
        }
    }
    Some(last - 2)
}

/// 当天是节气则返回名称
pub fn on(date: Date) -> Option<&'static str> {
    let k = index_at(date)?;
    (date_of(date.year, k)? == date).then(|| NAMES[k.rem_euclid(24) as usize])
}

/// 当天或之前最近的节气名
pub fn current(date: Date) -> Option<&'static str> {
    index_at(date).map(|k| NAMES[k.rem_euclid(24) as usize])
}

/// 当天之后最近的节气
pub fn next(date: Date) -> Option<(&'static str, Date)> {
    let k = index_at(date)? + 1;
    Some((NAMES[k.rem_euclid(24) as usize], date_of(date.year, k)?))
}

pub fn qingming(year: i32) -> Option<Date> {
    date_of(year, 6)
}

/// 月柱在六十甲子里的序号：从上一个"节"（小寒、立春、惊蛰……）当天起换月
pub fn month_pillar(date: Date) -> Option<u32> {
    let jie = index_at(date)?.div_euclid(2) + 1;
    Some((date.year * 12 + jie + 12).rem_euclid(60) as u32)
}
