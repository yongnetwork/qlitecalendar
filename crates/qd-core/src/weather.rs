//! 天气：数据、图标归类、城市名单。

use crate::cities_data::CITIES;
use crate::Date;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Weather {
    /// 南京
    pub city: String,
    /// 霾、多云、雷阵雨
    pub text: String,
    pub temp: i32,
    /// 今天的最低、最高气温
    pub range: Option<(i32, i32)>,
    pub humidity: Option<i32>,
    /// 东南风 ≤3级
    pub wind: String,
    /// 玄武区；按网络 IP 定位时为空
    pub district: String,
    /// 按坐标查的（电脑位置或选定的城市），不是按网络 IP 猜的
    pub precise: bool,
    /// 气象台发布的时刻，如 14:50；没有时为空
    pub report: String,
    /// 今天起的逐日预报，最多几天；没有时为空
    pub days: Vec<Day>,
}

/// 预报的一天
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub date: Date,
    /// 白天、夜间的天气现象
    pub day_text: String,
    pub night_text: String,
    /// 最低、最高气温
    pub range: Option<(i32, i32)>,
    /// 白天的风，如 北风 1-3级
    pub wind: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Sun,
    /// 夜里的晴
    Moon,
    Cloud,
    Rain,
    Snow,
    Thunder,
    Fog,
    Wind,
}

/// 与小程序 utils/weather.ts 的归类一致；夜里的晴画月亮
pub fn icon_of(text: &str, night: bool) -> Icon {
    let has = |chars: &str| text.chars().any(|c| chars.contains(c));
    match () {
        _ if has("雷") => Icon::Thunder,
        _ if has("雪冰霰") => Icon::Snow,
        _ if has("雨") => Icon::Rain,
        _ if has("雾霾沙尘") => Icon::Fog,
        _ if has("风") => Icon::Wind,
        _ if has("晴") && night => Icon::Moon,
        _ if has("晴") => Icon::Sun,
        _ => Icon::Cloud,
    }
}

/// 今天、明天、后天，再往后是周几
pub fn day_name(date: Date, today: Date) -> String {
    match date.to_days() - today.to_days() {
        0 => "今天".into(),
        1 => "明天".into(),
        2 => "后天".into(),
        _ => format!("周{}", date.weekday_name()),
    }
}

impl Weather {
    pub fn icon(&self) -> Icon {
        icon_of(&self.text, false)
    }

    /// 从今天起的预报。缓存里可能还有昨天的，去掉
    pub fn upcoming(&self, today: Date) -> impl Iterator<Item = &Day> {
        self.days.iter().filter(move |d| d.date >= today)
    }

    /// 10~23°
    pub fn range_text(&self) -> String {
        self.range.map(|(l, h)| format!("{l}~{h}°")).unwrap_or_default()
    }
}

/// 粗略判断在国内：天气接口只覆盖国内，和后端的判断一致
pub fn in_china(lat: f64, lng: f64) -> bool {
    (3.0..=54.0).contains(&lat) && (73.0..=136.0).contains(&lng)
}

/// 定位得到的 WGS-84 坐标换成国内地图用的 GCJ-02（偏移几百米，不换会定到隔壁区县）。
/// 国外的坐标原样返回。
pub fn wgs_to_gcj(lat: f64, lng: f64) -> (f64, f64) {
    use std::f64::consts::PI;
    const A: f64 = 6_378_245.0;
    const EE: f64 = 0.006_693_421_622_965_943;
    if !in_china(lat, lng) {
        return (lat, lng);
    }
    let (x, y) = (lng - 105.0, lat - 35.0);
    let wave = |a: f64, b: f64| {
        (20.0 * (6.0 * x * PI).sin() + 20.0 * (2.0 * x * PI).sin()) * 2.0 / 3.0 + a + b
    };
    let d_lat = -100.0
        + 2.0 * x
        + 3.0 * y
        + 0.2 * y * y
        + 0.1 * x * y
        + 0.2 * x.abs().sqrt()
        + wave(
            (20.0 * (y * PI).sin() + 40.0 * (y / 3.0 * PI).sin()) * 2.0 / 3.0,
            (160.0 * (y / 12.0 * PI).sin() + 320.0 * (y * PI / 30.0).sin()) * 2.0 / 3.0,
        );
    let d_lng = 300.0
        + x
        + 2.0 * y
        + 0.1 * x * x
        + 0.1 * x * y
        + 0.1 * x.abs().sqrt()
        + wave(
            (20.0 * (x * PI).sin() + 40.0 * (x / 3.0 * PI).sin()) * 2.0 / 3.0,
            (150.0 * (x / 12.0 * PI).sin() + 300.0 * (x / 30.0 * PI).sin()) * 2.0 / 3.0,
        );
    let rad = lat / 180.0 * PI;
    let magic = 1.0 - EE * rad.sin() * rad.sin();
    let sqrt = magic.sqrt();
    let d_lat = d_lat * 180.0 / ((A * (1.0 - EE)) / (magic * sqrt) * PI);
    let d_lng = d_lng * 180.0 / (A / sqrt * rad.cos() * PI);
    (lat + d_lat, lng + d_lng)
}

/// 天气数据最多用这么久，再旧就不显示
pub const MAX_AGE_MS: i64 = 6 * 3_600_000;

/// 名单里的一个城市：第几个省、第几个市
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityId {
    pub province: u8,
    pub city: u8,
}

pub fn provinces() -> impl Iterator<Item = &'static str> {
    CITIES.iter().map(|p| p.0)
}

pub fn cities(province: u8) -> impl Iterator<Item = &'static str> {
    CITIES.get(usize::from(province)).map(|p| p.1).unwrap_or_default().iter().map(|c| c.0)
}

pub fn province_name(province: u8) -> &'static str {
    CITIES.get(usize::from(province)).map_or("", |p| p.0)
}

impl CityId {
    fn row(self) -> Option<&'static (&'static str, i16, i16)> {
        CITIES.get(usize::from(self.province))?.1.get(usize::from(self.city))
    }

    pub fn name(self) -> &'static str {
        self.row().map_or("", |r| r.0)
    }

    /// 纬度、经度，各乘 100
    pub fn location(self) -> Option<(i16, i16)> {
        self.row().map(|r| (r.1, r.2))
    }

    /// 存进设置的写法：江苏/南京。不存编号，名单增减后才不会张冠李戴
    pub fn text(self) -> String {
        format!("{}/{}", province_name(self.province), self.name())
    }

    pub fn parse(text: &str) -> Option<CityId> {
        let (p, c) = text.split_once('/')?;
        let province = CITIES.iter().position(|x| x.0 == p)?;
        let city = CITIES[province].1.iter().position(|x| x.0 == c)?;
        Some(CityId { province: province as u8, city: city as u8 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str) -> Weather {
        Weather {
            city: "南京".into(),
            text: text.into(),
            temp: 16,
            range: Some((10, 23)),
            humidity: None,
            wind: String::new(),
            district: String::new(),
            precise: false,
            report: String::new(),
            days: Vec::new(),
        }
    }

    #[test]
    fn night_clear_sky_is_a_moon() {
        assert_eq!(icon_of("晴", true), Icon::Moon);
        assert_eq!(icon_of("晴", false), Icon::Sun);
        assert_eq!(icon_of("小雨", true), Icon::Rain);
    }

    #[test]
    fn day_names() {
        let today = Date::new(2026, 12, 6);
        let names: Vec<String> = (0..5).map(|i| day_name(today.add_days(i), today)).collect();
        assert_eq!(names, ["今天", "明天", "后天", "周三", "周四"]);
    }

    #[test]
    fn old_days_are_skipped() {
        let day = |d: u32| Day {
            date: Date::new(2026, 12, d),
            day_text: "晴".into(),
            night_text: "晴".into(),
            range: None,
            wind: String::new(),
        };
        let w = Weather { days: vec![day(5), day(6), day(7)], ..w("晴") };
        let left: Vec<u32> = w.upcoming(Date::new(2026, 12, 6)).map(|d| d.date.day).collect();
        assert_eq!(left, [6, 7]);
    }

    #[test]
    fn gps_coordinates_are_shifted_like_chinese_maps() {
        // 天安门：WGS-84 (39.90872, 116.39748)，高德上是 (39.91012, 116.40372) 附近
        let (lat, lng) = wgs_to_gcj(39.90872, 116.39748);
        assert!((lat - 39.91012).abs() < 0.0005 && (lng - 116.40372).abs() < 0.0005, "{lat} {lng}");
        // 全国范围都是几百米的偏移
        for (lat, lng) in
            [(45.75, 126.65), (22.54, 114.06), (43.82, 87.62), (29.65, 91.13), (18.25, 109.5)]
        {
            let (a, b) = wgs_to_gcj(lat, lng);
            let meters =
                ((a - lat) * 111_000.0).hypot((b - lng) * 111_000.0 * lat.to_radians().cos());
            assert!((50.0..1200.0).contains(&meters), "{lat},{lng}: {meters}");
        }
        // 国外不动
        for p in [(37.77, -122.42), (51.5, -0.12), (1.29, 103.85), (-33.87, 151.21)] {
            assert_eq!(wgs_to_gcj(p.0, p.1), p);
        }
    }

    #[test]
    fn icons() {
        for (text, icon) in [
            ("晴", Icon::Sun),
            ("晴间多云", Icon::Sun),
            ("多云", Icon::Cloud),
            ("阴", Icon::Cloud),
            ("雷阵雨并伴有冰雹", Icon::Thunder),
            ("小雨-中雨", Icon::Rain),
            ("雨雪天气", Icon::Snow),
            ("冻雨", Icon::Rain),
            ("霾", Icon::Fog),
            ("强沙尘暴", Icon::Fog),
            ("大风", Icon::Wind),
            ("热带风暴", Icon::Wind),
            ("未知", Icon::Cloud),
        ] {
            assert_eq!(w(text).icon(), icon, "{text}");
        }
    }

    #[test]
    fn every_city_round_trips_and_is_in_china() {
        let mut n = 0;
        for (p, name) in provinces().enumerate() {
            assert!(!name.is_empty());
            for (c, _) in cities(p as u8).enumerate() {
                let id = CityId { province: p as u8, city: c as u8 };
                assert_eq!(CityId::parse(&id.text()), Some(id), "{}", id.text());
                let (lat, lng) = id.location().unwrap();
                assert!((300..=5400).contains(&lat) && (7300..=13600).contains(&lng));
                n += 1;
            }
        }
        assert!(n > 350 && provinces().count() == 31, "{n}");
    }

    #[test]
    fn unknown_cities_are_harmless() {
        for t in ["", "江苏", "江苏/", "/南京", "江苏/火星", "江苏/南京/x"] {
            assert_eq!(CityId::parse(t), None, "{t}");
        }
        let bad = CityId { province: 99, city: 99 };
        assert_eq!((bad.name(), bad.location()), ("", None));
        assert_eq!(cities(99).count(), 0);
    }
}
