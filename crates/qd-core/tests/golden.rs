//! 与小程序逐日核对。标准答案由 tools/gen-almanac/golden.cjs 直接运行小程序的 almanac.ts 得到。
//! 哈希对不上时：先跑 golden.cjs，再跑 `cargo test -p qd-core --test golden -- --ignored`
//! 逐行列出差异。

use std::path::Path;

use qd_core::calendar::{cell, detail, next_term, upcoming_holidays, Holidays};
use qd_core::date::days_in_month;
use qd_core::Date;

fn ymd(d: Date) -> String {
    format!("{}-{:02}-{:02}", d.year, d.month, d.day)
}

fn day_line(date: Date, holidays: &Holidays) -> String {
    let c = cell(date, holidays);
    let d = detail(date).unwrap();
    let positions: Vec<String> = d.positions.iter().map(|(k, v)| format!("{k}{v}")).collect();
    let hours: Vec<String> = d
        .hours
        .iter()
        .map(|h| format!("{}{}{}", h.zhi, h.range, if h.lucky { "吉" } else { "凶" }))
        .collect();
    [
        ymd(date),
        c.label,
        u8::from(c.highlight).to_string(),
        c.badge.text().to_string(),
        d.lunar,
        d.ganzhi,
        d.zodiac.to_string(),
        d.term,
        d.festivals.join(","),
        d.yi.join(","),
        d.ji.join(","),
        d.chong_sha,
        positions.join(","),
        hours.join(","),
    ]
    .join("|")
}

fn count_line(date: Date, holidays: &Holidays) -> String {
    let t = next_term(date).unwrap();
    let list: Vec<String> = upcoming_holidays(date, holidays, 3)
        .iter()
        .map(|h| format!("{},{},{}", h.name, h.text, h.days))
        .collect();
    format!("{}|{},{},{}|{}", ymd(date), t.name, t.date, t.days, list.join(";"))
}

/// 1900-12 到 2100-01 的每个月
fn months() -> impl Iterator<Item = (i32, u32)> {
    (1900..=2100)
        .flat_map(|y| (1..=12).map(move |m| (y, m)))
        .filter(|&(y, m)| (190_012..=210_001).contains(&(y * 100 + m as i32)))
}

fn month_days(y: i32, m: u32) -> Vec<String> {
    let h = Holidays::default();
    (1..=days_in_month(y, m)).map(|d| day_line(Date::new(y, m, d), &h)).collect()
}

fn month_counts(y: i32, m: u32) -> Vec<String> {
    if !(1901..=2099).contains(&y) {
        return Vec::new();
    }
    let h = Holidays::default();
    (1..=days_in_month(y, m))
        .filter(|d| (2000..=2030).contains(&y) || d % 5 == 1)
        .map(|d| count_line(Date::new(y, m, d), &h))
        .collect()
}

fn fnv(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

fn check(golden: &str, lines_of: fn(i32, u32) -> Vec<String>) {
    let got: Vec<String> = months()
        .map(|(y, m)| (y, m, lines_of(y, m)))
        .filter(|x| !x.2.is_empty())
        .map(|(y, m, l)| format!("{y}-{m:02} {:08x}", fnv(&l.join("\n"))))
        .collect();
    let want: Vec<&str> = golden.lines().collect();
    assert_eq!(got.len(), want.len());
    let bad: Vec<&str> =
        got.iter().zip(&want).filter(|(g, w)| g.as_str() != **w).map(|(_, w)| &w[..7]).collect();
    assert!(bad.is_empty(), "{} 个月与小程序不一致：{:?}", bad.len(), &bad[..bad.len().min(20)]);
}

#[test]
fn every_day_matches_the_mini_program() {
    check(include_str!("golden/days.txt"), month_days);
}

#[test]
fn countdowns_match_the_mini_program() {
    check(include_str!("golden/countdown.txt"), month_counts);
}

#[test]
fn readable_samples() {
    let h = Holidays::default();
    for want in include_str!("golden/samples.txt").lines() {
        let p: Vec<i32> = want[..10].split('-').map(|s| s.parse().unwrap()).collect();
        assert_eq!(day_line(Date::new(p[0], p[1] as u32, p[2] as u32), &h), want);
    }
}

#[test]
#[ignore = "需要先跑 golden.cjs 生成完整内容"]
fn full_diff() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/golden");
    type Lines = fn(i32, u32) -> Vec<String>;
    let mut total = 0;
    for (name, lines_of) in [("days", month_days as Lines), ("countdown", month_counts as Lines)] {
        let want = std::fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
        let got: Vec<String> = months().flat_map(|(y, m)| lines_of(y, m)).collect();
        assert_eq!(got.len(), want.lines().count());
        let diff: Vec<_> = got.iter().zip(want.lines()).filter(|(g, w)| g != w).collect();
        println!("{name}: {} 行，{} 行不同", got.len(), diff.len());
        diff.iter().take(30).for_each(|(g, w)| println!("- 小程序 {w}\n+ PC     {g}"));
        total += diff.len();
    }
    assert_eq!(total, 0);
}
