//! 万年历。规则与小程序 utils/almanac.ts 一致，tests/golden.rs 逐日核对。
//! 数据表由小程序的 lunar.js 生成（tools/gen-almanac），这里只查表，不做天文计算。

mod almanac;
mod countdown;
#[rustfmt::skip]
mod data;
pub mod holiday;
mod lunar;
mod term;

pub use almanac::{cell, detail, tooltip, Badge, Cell, DayDetail, HourLuck};
pub use countdown::{next_term, upcoming_holidays, HolidayCountdown, TermCountdown};
pub use holiday::{Holiday, Holidays};
pub use lunar::Lunar;

use crate::Date;

/// 界面允许翻到的范围。数据表前后各多出一年，月历首尾的相邻月也能正常显示。
pub const MIN_YEAR: i32 = 1901;
pub const MAX_YEAR: i32 = 2099;

pub fn in_range(date: Date) -> bool {
    (MIN_YEAR..=MAX_YEAR).contains(&date.year)
}
