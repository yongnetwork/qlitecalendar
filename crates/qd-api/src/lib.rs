//! 后端接口：只负责拼请求、解析响应，真正发 HTTP 由各平台实现。
//! 服务端代码在 miniprogram-1/server/src/routes/desktop.ts。扫码登录在第二阶段加入。
#![forbid(unsafe_code)]

pub mod json;

use std::borrow::Cow;

use json::Json;
use qd_core::calendar::Holiday;
use qd_core::date::days_in_month;
use qd_core::weather::{Day, Weather};
use qd_core::Date;

/// 与小程序原版共用的后端；公开仓库默认用占位域名，正式打包时可通过编译期环境变量 QINGDIAN_API_BASE 注入
pub const BASE_URL: &str = match option_env!("QINGDIAN_API_BASE") {
    Some(url) => {
        if url.is_empty() {
            "https://api.example.com"
        } else {
            url
        }
    }
    None => "https://api.example.com",
};
pub const VERSION_PATH: &str = "/api/desktop/version";

pub fn holidays_path(year: i32) -> String {
    format!("/api/desktop/holidays?year={year}")
}

/// 一年的安排有三十来条，远超这个数就是数据有问题
const MAX_DAYS: usize = 120;
/// 放假、调休都在节日前后，离得太远就是数据有问题
const MAX_OFFSET: i32 = 40;

fn parse_date(s: &str) -> Option<Date> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let number = |r: std::ops::Range<usize>| -> Option<u32> {
        let part = s.get(r)?;
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (y, m, d) = (number(0..4)? as i32, number(5..7)?, number(8..10)?);
    ((1..=12).contains(&m) && (1..=days_in_month(y, m)).contains(&d)).then(|| Date::new(y, m, d))
}

fn parse_holiday(j: &Json, year: i32) -> Option<Holiday> {
    let date = parse_date(j.get("date")?.as_str()?)?;
    let target = parse_date(j.get("target")?.as_str()?)?;
    let name = j.get("name")?.as_str()?;
    let work = j.get("work")?.as_bool()?;
    let near = (date.to_days() - target.to_days()).abs() <= MAX_OFFSET;
    let name_ok = (1..=12).contains(&name.chars().count());
    (target.year == year && near && name_ok).then(|| Holiday {
        date,
        name: Cow::Owned(name.to_string()),
        work,
        target,
    })
}

/// 解析某一年的放假安排。有一条不对就整个不要：半份安排比没有更误导人。
/// 还没公布的年份是空列表，也返回 None。
pub fn parse_holidays(text: &str, year: i32) -> Option<Vec<Holiday>> {
    let j = Json::parse(text)?;
    if j.get("year")?.as_int()? != year {
        return None;
    }
    let days = j.get("days")?.as_array()?;
    if days.is_empty() || days.len() > MAX_DAYS {
        return None;
    }
    let list: Vec<Holiday> = days.iter().map(|d| parse_holiday(d, year)).collect::<Option<_>>()?;
    let mut dates: Vec<Date> = list.iter().map(|h| h.date).collect();
    dates.sort();
    dates.dedup();
    (dates.len() == list.len()).then_some(list)
}

/// 不带坐标时，后端按网络位置大致定位
pub fn weather_path(location: Option<(i16, i16)>) -> String {
    match location {
        Some((lat, lng)) => {
            let deg = |v: i16| f64::from(v) / 100.0;
            format!("/api/weather?lat={:.2}&lng={:.2}", deg(lat), deg(lng))
        }
        None => "/api/weather".to_string(),
    }
}

fn parse_degrees(j: Option<&Json>) -> Option<i32> {
    match j? {
        Json::Number(n) if (-80.0..=60.0).contains(n) => Some(n.round() as i32),
        _ => None,
    }
}

/// 一段文字；太长或带控制字符的不要，缺了是空的
fn text_field(j: &Json, key: &str, max: usize) -> Option<String> {
    let s = j.get(key).and_then(Json::as_str).unwrap_or_default().trim();
    let ok = s.chars().count() <= max && !s.chars().any(char::is_control);
    ok.then(|| s.to_string())
}

fn range_of(j: &Json) -> Option<(i32, i32)> {
    let (low, high) = (parse_degrees(j.get("low")), parse_degrees(j.get("high")));
    low.zip(high).filter(|(l, h)| l <= h)
}

/// 逐日预报最多要这么多天
const MAX_FORECAST_DAYS: usize = 7;

/// 预报的一天。日期、天气不对的那天不要，别的天照用
fn parse_day(j: &Json) -> Option<Day> {
    let day_text = text_field(j, "dayWeather", 12)?;
    let night_text = text_field(j, "nightWeather", 12)?;
    (!day_text.is_empty()).then_some(())?;
    Some(Day {
        date: parse_date(j.get("date")?.as_str()?)?,
        night_text: if night_text.is_empty() { day_text.clone() } else { night_text },
        day_text,
        range: range_of(j),
        wind: text_field(j, "wind", 12).unwrap_or_default(),
    })
}

/// 2026-12-06 14:50:00 → 14:50
fn report_time(s: &str) -> String {
    let time = s.split(' ').nth(1).unwrap_or_default();
    let ok = time.len() >= 5 && time.as_bytes()[2] == b':';
    let digits = time.get(..5).is_some_and(|t| t.chars().filter(char::is_ascii_digit).count() == 4);
    if ok && digits {
        time[..5].to_string()
    } else {
        String::new()
    }
}

/// 没有天气现象的不要：个别地方后端查不到，会返回空文字和 0 度，显示出来是错的。
pub fn parse_weather(text: &str) -> Option<Weather> {
    let j = Json::parse(text)?;
    let field = |key: &str, max: usize| text_field(&j, key, max);
    let name = field("city", 20)?;
    let what = field("weather", 12)?;
    if name.is_empty() || what.is_empty() {
        return None;
    }
    let mut days: Vec<Day> = j
        .get("days")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(parse_day)
        .take(MAX_FORECAST_DAYS)
        .collect();
    // 日期要一天接一天；乱了就整个不要，免得把周三的天气写到周四
    let in_order = days.windows(2).all(|w| w[1].date.to_days() - w[0].date.to_days() == 1);
    if !in_order {
        days.clear();
    }
    Some(Weather {
        city: name.strip_suffix('市').unwrap_or(&name).to_string(),
        text: what,
        temp: parse_degrees(j.get("temp"))?,
        range: range_of(&j),
        humidity: j.get("humidity").and_then(Json::as_int).filter(|h| (0..=100).contains(h)),
        wind: field("wind", 12).unwrap_or_default(),
        district: field("district", 12).unwrap_or_default(),
        precise: j.get("source").and_then(Json::as_str) == Some("gps"),
        report: report_time(&field("reportTime", 20).unwrap_or_default()),
        days,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub notes: String,
}

fn version_numbers(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.').map(|p| p.parse::<u32>().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// 比 current 新的版本；已是最新或内容不对返回 None。
/// 下载地址只接受自家域名，就算响应被篡改也不会把用户带到别处。
pub fn parse_newer_release(text: &str, current: &str) -> Option<Release> {
    let j = Json::parse(text)?;
    let version = j.get("latest")?.as_str()?;
    if version_numbers(version)? <= version_numbers(current)? {
        return None;
    }
    let url = j.get("url")?.as_str()?;
    let safe = url.bytes().all(|b| b.is_ascii_graphic() && !b"\"'<>\\^`{|}".contains(&b));
    if !url.starts_with(&format!("{BASE_URL}/")) || !safe || url.len() > 300 {
        return None;
    }
    let notes = j.get("notes").and_then(Json::as_str).unwrap_or_default().to_string();
    Some(Release { version: version.to_string(), url: url.to_string(), notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qd_core::calendar::Holidays;

    fn plan(days: &str) -> String {
        format!("{{\"year\":2028,\"days\":[{days}]}}")
    }

    fn day(date: &str, target: &str) -> String {
        format!(
            "{{\"date\":\"{date}\",\"name\":\"元旦节\",\"work\":false,\"target\":\"{target}\"}}"
        )
    }

    #[test]
    fn holidays() {
        let text =
            plan(&[day("2027-12-31", "2028-01-01"), day("2028-01-01", "2028-01-01")].join(","));
        let list = parse_holidays(&text, 2028).unwrap();
        assert_eq!(list.len(), 2);
        let mut h = Holidays::default();
        assert!(h.get(Date::new(2028, 1, 1)).is_none());
        h.replace_year(2028, list);
        assert!(h.get(Date::new(2027, 12, 31)).is_some_and(|x| !x.work));
    }

    #[test]
    fn suspicious_holidays_are_rejected_as_a_whole() {
        let good = day("2028-01-01", "2028-01-01");
        for bad in [
            day("2028-02-30", "2028-01-01"),
            day("2028-13-01", "2028-01-01"),
            day("2028-1-01", "2028-01-01"),
            day("2028-01-0一", "2028-01-01"),
            day("+028-01-01", "2028-01-01"),
            day("2028-06-01", "2028-01-01"),
            day("2027-10-01", "2027-10-01"),
            day("2028-01-01", "2028-01-01"),
            "{\"date\":\"2028-01-02\"}".into(),
            "1".into(),
        ] {
            assert_eq!(parse_holidays(&plan(&format!("{good},{bad}")), 2028), None, "{bad}");
        }
        assert_eq!(parse_holidays(&plan(&good), 2027), None, "年份对不上");
        assert_eq!(parse_holidays(&plan(""), 2028), None, "还没公布");
        assert_eq!(parse_holidays("<html>502</html>", 2028), None);
    }

    #[test]
    fn weather() {
        // 线上的真实响应
        let real = "{\"city\":\"南京市\",\"district\":\"\",\"weather\":\"霾\",\"temp\":16,\"low\":10,\"high\":23,\"humidity\":63,\"wind\":\"东南风 ≤3级\",\"reportTime\":\"2026-12-01 20:32:04\",\"source\":\"ip\"}";
        let w = parse_weather(real).unwrap();
        assert_eq!((w.city.as_str(), w.text.as_str(), w.temp), ("南京", "霾", 16));
        assert_eq!(
            (w.range, w.humidity, w.wind.as_str()),
            (Some((10, 23)), Some(63), "东南风 ≤3级")
        );
        assert_eq!(w.range_text(), "10~23°");
        assert_eq!((w.district.as_str(), w.precise), ("", false));
        let gps = real
            .replace("\"district\":\"\"", "\"district\":\"玄武区\"")
            .replace("\"ip\"", "\"gps\"");
        let w = parse_weather(&gps).unwrap();
        assert_eq!((w.city.as_str(), w.district.as_str(), w.precise), ("南京", "玄武区", true));
        // 三沙：没有预报；零下
        let w = parse_weather(
            "{\"city\":\"三沙市\",\"weather\":\"多云\",\"temp\":-2.6,\"low\":null,\"high\":null}",
        )
        .unwrap();
        assert_eq!((w.temp, w.range, w.range_text().as_str()), (-3, None, ""));
        // 香港：后端查不到，返回空文字和 0 度
        let hk =
            "{\"city\":\"香港特别行政区\",\"district\":\"中西区\",\"weather\":\"\",\"temp\":0}";
        for bad in [
            hk,
            "",
            "{}",
            "{\"message\":\"天气获取失败，请稍后再试\"}",
            "{\"city\":\"南京市\",\"weather\":\"晴\"}",
            "{\"city\":\"南京市\",\"weather\":\"晴\",\"temp\":999}",
            "{\"city\":\"南京市\",\"weather\":\"晴\",\"temp\":\"16\"}",
            "{\"city\":\"\",\"weather\":\"晴\",\"temp\":16}",
            "{\"city\":\"南京市\",\"weather\":\"一二三四五六七八九十一二三\",\"temp\":16}",
            "{\"city\":\"南\\n京\",\"weather\":\"晴\",\"temp\":16}",
        ] {
            assert_eq!(parse_weather(bad), None, "{bad}");
        }
    }

    #[test]
    fn weather_with_forecast() {
        // 本地服务端测试跑出来的真实形状
        let day = |date: &str, dw: &str, nw: &str, high: i32, low: i32| {
            format!("{{\"date\":\"{date}\",\"dayWeather\":\"{dw}\",\"nightWeather\":\"{nw}\",\"high\":{high},\"low\":{low},\"wind\":\"北风 1-3级\"}}")
        };
        let with = |days: &[String]| {
            format!("{{\"city\":\"湘潭市\",\"weather\":\"晴\",\"temp\":8,\"low\":1,\"high\":12,\"reportTime\":\"2026-12-06 14:50:00\",\"source\":\"gps\",\"days\":[{}]}}", days.join(","))
        };
        let four = [
            day("2026-12-06", "晴", "多云", 12, 1),
            day("2026-12-07", "小雨", "中雨", 9, 3),
            day("2026-12-08", "阴", "", -2, -9),
            day("2026-12-09", "雪", "晴", 0, -7),
        ];
        let w = parse_weather(&with(&four)).unwrap();
        assert_eq!(w.report, "14:50");
        assert_eq!(w.days.len(), 4);
        let d = &w.days[0];
        assert_eq!(
            (d.date, d.day_text.as_str(), d.night_text.as_str(), d.range, d.wind.as_str()),
            (Date::new(2026, 12, 6), "晴", "多云", Some((1, 12)), "北风 1-3级")
        );
        assert_eq!(w.days[2].night_text, "阴", "没有夜间天气就用白天的");
        assert_eq!(w.days[2].range, Some((-9, -2)));
        // 坏的一天单独去掉；顺序乱了整个不要
        let bad = day("2026-12-07", "", "", 9, 3);
        assert_eq!(parse_weather(&with(&[four[0].clone(), bad])).unwrap().days.len(), 1);
        let shuffled = [four[1].clone(), four[0].clone()];
        assert!(parse_weather(&with(&shuffled)).unwrap().days.is_empty());
        let gap = [four[0].clone(), four[2].clone()];
        assert!(parse_weather(&with(&gap)).unwrap().days.is_empty());
        // 老后端没有这两项
        let w = parse_weather("{\"city\":\"南京市\",\"weather\":\"晴\",\"temp\":16}").unwrap();
        assert!(w.days.is_empty() && w.report.is_empty());
        for (raw, want) in
            [("2026-12-06 14:50:00", "14:50"), ("", ""), ("14:50", ""), ("x 1:2", "")]
        {
            assert_eq!(report_time(raw), want, "{raw}");
        }
    }

    #[test]
    fn weather_paths() {
        assert_eq!(weather_path(None), "/api/weather");
        assert_eq!(weather_path(Some((3206, 11878))), "/api/weather?lat=32.06&lng=118.78");
        assert_eq!(weather_path(Some((905, 7300))), "/api/weather?lat=9.05&lng=73.00");
    }

    #[test]
    fn releases() {
        let j =
            |v: &str, u: &str| format!("{{\"latest\":\"{v}\",\"url\":\"{u}\",\"notes\":\"n\"}}");
        let ok = format!("{BASE_URL}/calendar/");
        let newer = |v: &str| parse_newer_release(&j(v, &ok), "0.1.0").is_some();
        assert!(newer("0.1.1") && newer("0.10.0") && newer("1.0.0"));
        assert!(!newer("0.1.0") && !newer("0.0.9"));
        // 按数字比，不按字符串比
        assert!(parse_newer_release(&j("0.10.0", &ok), "0.9.0").is_some());
        for v in ["", "1", "1.2", "1.2.3.4", "v1.2.3", "a.b.c", "1.2.-3"] {
            assert!(!newer(v), "{v}");
        }
    }

    #[test]
    fn download_links_must_be_ours() {
        let host = BASE_URL.strip_prefix("https://").unwrap_or("api.example.com");
        let http_url = format!("http://{host}/x");
        let evil_sub = format!("https://{host}.evil.com/");
        let evil_at = format!("https://{host}@evil.com/");
        let evil_path = format!("https://evil.com/{BASE_URL}/");
        let space_url = format!("{BASE_URL}/a b");
        let quote_url = format!("{BASE_URL}/a\\\"b");
        for u in [
            "",
            http_url.as_str(),
            BASE_URL,
            evil_sub.as_str(),
            evil_at.as_str(),
            evil_path.as_str(),
            "file:///c:/windows/system32/calc.exe",
            space_url.as_str(),
            quote_url.as_str(),
        ] {
            let text = format!("{{\"latest\":\"9.0.0\",\"url\":\"{u}\"}}");
            assert_eq!(parse_newer_release(&text, "0.1.0"), None, "{u}");
        }
    }
}
