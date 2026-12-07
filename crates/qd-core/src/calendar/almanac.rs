//! 月历格子和某一天的黄历详情。

use super::data::{HOUR_LUCK, POSITIONS, SHA, YI_JI, YI_JI_INDEX, YI_JI_WORDS};
use super::{term, Holidays, Lunar};
use crate::Date;

const GAN: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
const ZHI: [&str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
const ANIMALS: [&str; 12] =
    ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];

const LUNAR_FESTIVALS: [(u32, u32, &str); 8] = [
    (1, 1, "春节"),
    (1, 15, "元宵节"),
    (2, 2, "龙头节"),
    (5, 5, "端午节"),
    (7, 7, "七夕节"),
    (8, 15, "中秋节"),
    (9, 9, "重阳节"),
    (12, 8, "腊八节"),
];

/// 公历只显示主要节日，避免"世界××日"挤掉农历
const SOLAR_FESTIVALS: [(u32, u32, &str); 11] = [
    (1, 1, "元旦节"),
    (3, 8, "妇女节"),
    (3, 12, "植树节"),
    (5, 1, "劳动节"),
    (5, 4, "青年节"),
    (6, 1, "儿童节"),
    (7, 1, "建党节"),
    (8, 1, "建军节"),
    (9, 10, "教师节"),
    (10, 1, "国庆节"),
    (12, 25, "圣诞节"),
];

/// 时辰对应的钟点，子时跨 23 点到 1 点
const HOUR_RANGES: [&str; 12] = [
    "23-1", "1-3", "3-5", "5-7", "7-9", "9-11", "11-13", "13-15", "15-17", "17-19", "19-21",
    "21-23",
];

/// 详情里宜、忌各最多显示几项
const MAX_YI_JI: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    None,
    Rest,
    Work,
}

impl Badge {
    pub fn text(self) -> &'static str {
        match self {
            Badge::None => "",
            Badge::Rest => "休",
            Badge::Work => "班",
        }
    }
}

/// 月历一格里的小字
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// 优先级：节日 > 节气 > 初一显示月名 > 农历日。超出数据范围为空
    pub label: String,
    /// 节日、节气用强调色
    pub highlight: bool,
    pub badge: Badge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HourLuck {
    pub zhi: &'static str,
    pub range: &'static str,
    pub lucky: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayDetail {
    /// 农历十月廿二
    pub lunar: String,
    /// 丙午年 己亥月 戊申日
    pub ganzhi: String,
    pub zodiac: &'static str,
    /// 今日小雪 / 小雪后
    pub term: String,
    pub festivals: Vec<&'static str>,
    pub yi: Vec<&'static str>,
    pub ji: Vec<&'static str>,
    /// 冲虎 煞南
    pub chong_sha: String,
    /// 财神、喜神、福神方位
    pub positions: [(&'static str, &'static str); 3],
    /// 十二时辰吉凶，子时起
    pub hours: [HourLuck; 12],
}

fn pillar(index: u32) -> String {
    format!("{}{}", GAN[index as usize % 10], ZHI[index as usize % 12])
}

/// 除夕：腊月最后一天，廿九或三十（个别年份闰腊月也适用）
fn is_new_year_eve(date: Date, lunar: &Lunar) -> bool {
    lunar.month == 12
        && lunar.day >= 29
        && Lunar::from_date(date.add_days(1)).is_some_and(|next| next.year != lunar.year)
}

fn festivals(date: Date, lunar: &Lunar) -> Vec<&'static str> {
    let on = |list: &[(u32, u32, &'static str)], m, d| {
        list.iter().find(|f| (f.0, f.1) == (m, d)).map(|f| f.2)
    };
    let traditional = if lunar.leap { None } else { on(&LUNAR_FESTIVALS, lunar.month, lunar.day) };
    let eve = is_new_year_eve(date, lunar).then_some("除夕");
    let solar = on(&SOLAR_FESTIVALS, date.month, date.day);
    [traditional, eve, solar].into_iter().flatten().collect()
}

/// 格子里最多放三个字：四个字以上先去掉"节"
fn short_name(name: &str) -> String {
    let name =
        if name.chars().count() > 3 { name.strip_suffix('节').unwrap_or(name) } else { name };
    name.chars().take(3).collect()
}

pub fn cell(date: Date, holidays: &Holidays) -> Cell {
    let badge = match holidays.get(date) {
        None => Badge::None,
        Some(h) if h.work => Badge::Work,
        Some(_) => Badge::Rest,
    };
    let Some(lunar) = Lunar::from_date(date) else {
        return Cell { label: String::new(), highlight: false, badge };
    };
    let (label, highlight) = if let Some(f) = festivals(date, &lunar).first() {
        (short_name(f), true)
    } else if let Some(t) = term::on(date) {
        (t.to_string(), true)
    } else if lunar.day == 1 {
        (format!("{}月", lunar.month_name()), false)
    } else {
        (lunar.day_name(), false)
    };
    Cell { label, highlight, badge }
}

/// 从 at 开始读一组词，返回词表和下一组的位置
fn words(at: usize) -> (Vec<&'static str>, usize) {
    let n = usize::from(YI_JI[at]);
    let end = at + 1 + n;
    let list = YI_JI[at + 1..end]
        .iter()
        .take(MAX_YI_JI)
        .filter_map(|&w| YI_JI_WORDS.split(' ').nth(usize::from(w)))
        .collect();
    (list, end)
}

/// 超出数据范围返回 None
pub fn detail(date: Date) -> Option<DayDetail> {
    let lunar = Lunar::from_date(date)?;
    let month = term::month_pillar(date)?;
    let day = (date.to_days() + 17).rem_euclid(60) as u32;
    let year = (lunar.year - 4).rem_euclid(60) as u32;
    let (day_gan, day_zhi) = (day as usize % 10, day as usize % 12);

    let at = YI_JI_INDEX[(month % 12 * 60 + day) as usize];
    let (yi, at) = words(usize::from(at));
    let (ji, _) = words(at);

    let term = match term::on(date) {
        Some(name) => format!("今日{name}"),
        None => format!("{}后", term::current(date)?),
    };
    Some(DayDetail {
        lunar: format!("农历{}", lunar.text()),
        ganzhi: format!("{}年 {}月 {}日", pillar(year), pillar(month), pillar(day)),
        zodiac: ANIMALS[year as usize % 12],
        term,
        festivals: festivals(date, &lunar),
        yi,
        ji,
        chong_sha: format!("冲{} 煞{}", ANIMALS[(day_zhi + 6) % 12], SHA[day_zhi]),
        positions: [
            ("财神", POSITIONS[0][day_gan]),
            ("喜神", POSITIONS[1][day_gan]),
            ("福神", POSITIONS[2][day_gan]),
        ],
        hours: std::array::from_fn(|i| HourLuck {
            zhi: ZHI[i],
            range: HOUR_RANGES[i],
            lucky: HOUR_LUCK[day_zhi] >> i & 1 == 1,
        }),
    })
}

/// 托盘悬停提示
pub fn tooltip(date: Date) -> String {
    let mut text = date.long_text();
    if let Some(d) = detail(date) {
        text += &format!(
            "\n{} {}【{}】",
            d.lunar,
            &d.ganzhi[..d.ganzhi.find(' ').unwrap_or(0)],
            d.zodiac
        );
        let mut extra = d.festivals;
        extra.extend(term::on(date));
        if !extra.is_empty() {
            text += &format!("\n{}", extra.join(" "));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltips_fit_the_tray_limit() {
        assert_eq!(
            tooltip(Date::new(2026, 2, 17)),
            "2026年2月17日 星期二\n农历正月初一 丙午年【马】\n春节"
        );
        assert_eq!(tooltip(Date::new(1800, 1, 1)), "1800年1月1日 星期三");
        let mut date = Date::new(1901, 1, 1);
        while date.year < 2100 {
            assert!(tooltip(date).encode_utf16().count() < 128);
            date = date.add_days(1);
        }
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name("元旦节"), "元旦节");
        assert_eq!(short_name("消费者节"), "消费者");
        assert_eq!(short_name("除夕"), "除夕");
    }

    #[test]
    fn outside_the_table_is_blank_not_a_crash() {
        for date in [Date::new(1800, 1, 1), Date::new(1900, 1, 30), Date::new(2200, 6, 1)] {
            assert_eq!(cell(date, &Holidays::default()).label, "");
            assert_eq!(detail(date), None);
        }
    }

    #[test]
    fn every_supported_day_has_detail() {
        let mut date = Date::new(1900, 12, 1);
        while date <= Date::new(2100, 1, 31) {
            let d = detail(date).unwrap();
            assert!(!d.yi.is_empty() && !d.ji.is_empty(), "{date:?}");
            date = date.add_days(1);
        }
    }
}
