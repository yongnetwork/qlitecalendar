//! 设置与缓存存盘：%APPDATA%\QingDian\。
//! 环境变量 QINGDIAN_DATA 可以换目录，测试时用，免得动到真实设置。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use qd_api::{parse_holidays, parse_newer_release, parse_weather, Release};
use qd_core::calendar::Holidays;
use qd_core::settings::Settings;
use qd_core::weather::Weather;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn custom_dir() -> Option<PathBuf> {
    std::env::var_os("QINGDIAN_DATA").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn is_test() -> bool {
    custom_dir().is_some()
}

/// 测试实例默认不碰真正的任务栏，除非用 QINGDIAN_CLOCK=1 明确要求
pub fn may_replace_clock() -> bool {
    !is_test() || std::env::var_os("QINGDIAN_CLOCK").is_some_and(|v| v == "1")
}

/// 单实例按设置目录区分：测试实例不与正常运行的、也不与别的测试互斥。
/// 内核对象名里反斜杠有特殊含义，换掉。
pub fn instance_suffix() -> String {
    custom_dir().map(|d| format!(".{}", d.to_string_lossy().replace('\\', "/"))).unwrap_or_default()
}

pub fn dir() -> Option<PathBuf> {
    let standard = || Some(PathBuf::from(std::env::var_os("APPDATA")?).join("QingDian"));
    custom_dir().or_else(standard)
}

/// 后端地址。测试实例不连线上，除非用 QINGDIAN_API 指定本机的测试服务。
pub fn api_base() -> Option<String> {
    if is_test() {
        std::env::var("QINGDIAN_API").ok().filter(|v| !v.is_empty())
    } else {
        Some(qd_api::BASE_URL.to_string())
    }
}

/// 先写临时文件再改名：写到一半断电，原来的文件还在
pub fn write_atomic(file: &Path, data: &[u8]) -> io::Result<()> {
    let temp = file.with_extension("tmp");
    fs::write(&temp, data)?;
    fs::rename(&temp, file)
}

/// 读不到（第一次运行、文件损坏）就用默认值
fn load_from(dir: &Path) -> Settings {
    let bytes = fs::read(dir.join("settings.ini")).unwrap_or_default();
    Settings::parse(&String::from_utf8_lossy(&bytes))
}

fn save_to(dir: &Path, settings: &Settings) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    write_atomic(&dir.join("settings.ini"), settings.to_text().as_bytes())
}

pub fn load() -> Settings {
    dir().map(|d| load_from(&d)).unwrap_or_default()
}

pub fn save(settings: &Settings) -> bool {
    dir().is_some_and(|d| save_to(&d, settings).is_ok())
}

/// 缓存里某个文件的内容。缓存可能被改过，使用前都要重新校验。
fn cached(dir: &Path, name: &str) -> Option<String> {
    fs::read_to_string(dir.join("cache").join(name)).ok()
}

fn holidays_from(dir: &Path, year: i32) -> Holidays {
    let mut h = Holidays::default();
    for y in [year - 1, year, year + 1] {
        let text = cached(dir, &format!("holidays-{y}.json"));
        if let Some(list) = text.and_then(|t| parse_holidays(&t, y)) {
            h.replace_year(y, list);
        }
    }
    h
}

/// 内置数据叠加后端下发过的安排
pub fn holidays(year: i32) -> Holidays {
    dir().map(|d| holidays_from(&d, year)).unwrap_or_default()
}

/// 上次得知的新版本；已是最新返回 None
pub fn newer_release() -> Option<Release> {
    parse_newer_release(&cached(&dir()?, "version.json")?, VERSION)
}

/// 三部分各占一行：取得的时间、是哪里的、响应原文
pub fn save_weather(cache: &Path, key: &str, utc: i64, text: &str) -> bool {
    let data = format!("{utc}\n{key}\n{text}");
    write_atomic(&cache.join("weather.txt"), data.as_bytes()).is_ok()
}

fn parse_saved_weather(data: &str, key: &str) -> Option<(i64, Weather)> {
    let mut parts = data.splitn(3, '\n');
    let utc = parts.next()?.parse().ok()?;
    (parts.next()? == key).then_some(())?;
    Some((utc, parse_weather(parts.next()?)?))
}

/// 缓存里 key 对应的天气和取得的时间
pub fn weather(key: &str) -> Option<(i64, Weather)> {
    parse_saved_weather(&cached(&dir()?, "weather.txt")?, key)
}

/// 上次成功联网的 UTC 毫秒
pub fn last_fetch() -> Option<i64> {
    cached(&dir()?, "checked")?.trim().parse().ok()
}

pub fn set_last_fetch(utc: i64) {
    if let Some(d) = dir() {
        let _ = write_atomic(&d.join("cache").join("checked"), utc.to_string().as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qd_core::Date;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qd-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn save_load_and_overwrite() {
        let dir = temp("settings");
        let mut s = load_from(&dir);
        assert_eq!(s, Settings::default(), "没有文件时是默认值");
        for volume in [10, 90] {
            s.chime.volume = volume;
            save_to(&dir, &s).unwrap();
            assert_eq!(load_from(&dir), s);
        }
        assert!(!dir.join("settings.tmp").exists());
        fs::write(dir.join("settings.ini"), [0xFF, 0xFE, 0x00, 0x80]).unwrap();
        assert_eq!(load_from(&dir), Settings::default(), "损坏的文件不崩溃");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn weather_cache_belongs_to_one_place() {
        let dir = temp("weather");
        fs::create_dir_all(&dir).unwrap();
        let body = "{\"city\":\"南京市\",\"weather\":\"霾\",\"temp\":16}";
        assert!(save_weather(&dir, "auto", 1234, body));
        let data = fs::read_to_string(dir.join("weather.txt")).unwrap();
        let (utc, w) = parse_saved_weather(&data, "auto").unwrap();
        assert_eq!((utc, w.city.as_str(), w.temp), (1234, "南京", 16));
        assert_eq!(parse_saved_weather(&data, "3206,11878"), None, "换了城市不能用旧的");
        for bad in ["", "x", "1\nauto", "1\nauto\n{}", "x\nauto\n{}"] {
            assert_eq!(parse_saved_weather(bad, "auto"), None);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cached_holidays_override_builtin_and_damage_is_ignored() {
        let dir = temp("holidays");
        fs::create_dir_all(dir.join("cache")).unwrap();
        let file = dir.join("cache").join("holidays-2028.json");
        let day = Date::new(2028, 1, 3);
        let item = "{\"date\":\"2028-01-03\",\"name\":\"元旦节\",\"work\":false,\"target\":\"2028-01-01\"}";
        let text = format!("{{\"year\":2028,\"days\":[{item}]}}");
        fs::write(&file, &text).unwrap();
        assert!(holidays_from(&dir, 2027).get(day).is_some(), "提前一年就能用");
        assert!(holidays_from(&dir, 2028).get(day).is_some());
        fs::write(&file, &text[..40]).unwrap();
        assert!(holidays_from(&dir, 2028).get(day).is_none());
        // 内置的不受影响
        assert!(holidays_from(&dir, 2026).get(Date::new(2026, 10, 1)).is_some());
        fs::remove_dir_all(&dir).unwrap();
    }
}
