//! 设置。每行一个 `键 = 值`：单项写坏只影响自己，不认识的键原样保留，
//! 这样新旧版本来回换也不丢设置。

use crate::chime::{Rules, Sound};
use crate::hotkey::{self, Hotkey};
use crate::weather::CityId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub chime: Rules,
    /// None 是不用快捷键
    pub hotkey: Option<Hotkey>,
    /// 每周从星期日开始
    pub sunday_first: bool,
    /// 托盘图标只显示数字，不带方块底
    pub plain_icon: bool,
    /// 替换任务栏右下角的系统时钟
    pub replace_clock: bool,
    /// 任务栏时钟用 24 小时制，否则 12 小时制
    pub hour24: bool,
    /// 显示天气
    pub weather: bool,
    /// 天气的城市，None 是按网络位置自动定位
    pub city: Option<CityId>,
    /// 任务栏时钟第二行显示天气，而不是农历
    pub clock_weather: bool,
    /// 已经看过首次使用的引导
    pub welcomed: bool,
    /// 不认识的键，多半来自更新的版本
    unknown: Vec<(String, String)>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            chime: Rules::default(),
            hotkey: Some(hotkey::DEFAULT),
            sunday_first: false,
            plain_icon: false,
            replace_clock: true,
            hour24: true,
            weather: true,
            city: None,
            clock_weather: false,
            welcomed: false,
            unknown: Vec::new(),
        }
    }
}

/// 用户改了一项设置。托盘菜单和设置页共用
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Chime(bool),
    HalfHour(bool),
    Sound(Sound),
    Volume(u32),
    Quiet(bool),
    QuietFrom(u32),
    QuietTo(u32),
    Workdays(bool),
    MuteFullscreen(bool),
    MuteLocked(bool),
    ChimePopup(bool),
    Hotkey(Option<Hotkey>),
    SundayFirst(bool),
    PlainIcon(bool),
    ReplaceClock(bool),
    Hour24(bool),
    Weather(bool),
    City(Option<CityId>),
    ClockWeather(bool),
}

const DAY: u32 = 24 * 60;

fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "1" | "true" | "on" => Some(true),
        "0" | "false" | "off" => Some(false),
        _ => None,
    }
}

/// 08:30 -> 510
fn parse_time(v: &str) -> Option<u32> {
    let (h, m) = v.split_once(':')?;
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn set<T>(slot: &mut T, value: Option<T>) {
    if let Some(v) = value {
        *slot = v;
    }
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        // 记事本存的文件开头可能有 BOM
        for line in text.trim_start_matches('\u{FEFF}').lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';', '[']) {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            s.set(key.trim(), value.trim());
        }
        s
    }

    /// 值不合法时保持默认
    fn set(&mut self, key: &str, v: &str) {
        let c = &mut self.chime;
        match key {
            "chime" => set(&mut c.enabled, parse_bool(v)),
            "chime_half_hour" => set(&mut c.half_hour, parse_bool(v)),
            "chime_sound" => set(&mut c.sound, Sound::from_id(v)),
            "chime_volume" => set(&mut c.volume, v.parse().ok().filter(|n| (1..=100).contains(n))),
            "chime_quiet" => set(&mut c.quiet, parse_bool(v)),
            "chime_quiet_from" => set(&mut c.quiet_from, parse_time(v)),
            "chime_quiet_to" => set(&mut c.quiet_to, parse_time(v)),
            "chime_workdays_only" => set(&mut c.workdays_only, parse_bool(v)),
            "chime_mute_fullscreen" => set(&mut c.mute_fullscreen, parse_bool(v)),
            "chime_mute_locked" => set(&mut c.mute_locked, parse_bool(v)),
            "chime_popup" => set(&mut c.popup, parse_bool(v)),
            "hotkey" if v == "off" => self.hotkey = None,
            "hotkey" => set(&mut self.hotkey, Hotkey::parse(v).map(Some)),
            "sunday_first" => set(&mut self.sunday_first, parse_bool(v)),
            "plain_icon" => set(&mut self.plain_icon, parse_bool(v)),
            "replace_clock" => set(&mut self.replace_clock, parse_bool(v)),
            "clock_24h" => set(&mut self.hour24, parse_bool(v)),
            "weather" => set(&mut self.weather, parse_bool(v)),
            "weather_city" if v == "auto" => self.city = None,
            "weather_city" => set(&mut self.city, CityId::parse(v).map(Some)),
            "clock_weather" => set(&mut self.clock_weather, parse_bool(v)),
            "welcomed" => set(&mut self.welcomed, parse_bool(v)),
            "" => {}
            _ => {
                self.unknown.retain(|u| u.0 != key);
                self.unknown.push((key.to_string(), v.to_string()));
            }
        }
    }

    pub fn to_text(&self) -> String {
        let c = &self.chime;
        let on = |b: bool| if b { "on" } else { "off" }.to_string();
        let time = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
        let known = [
            ("chime", on(c.enabled)),
            ("chime_half_hour", on(c.half_hour)),
            ("chime_sound", c.sound.id().to_string()),
            ("chime_volume", c.volume.to_string()),
            ("chime_quiet", on(c.quiet)),
            ("chime_quiet_from", time(c.quiet_from)),
            ("chime_quiet_to", time(c.quiet_to)),
            ("chime_workdays_only", on(c.workdays_only)),
            ("chime_mute_fullscreen", on(c.mute_fullscreen)),
            ("chime_mute_locked", on(c.mute_locked)),
            ("chime_popup", on(c.popup)),
            ("hotkey", self.hotkey.map_or_else(|| "off".to_string(), Hotkey::text)),
            ("sunday_first", on(self.sunday_first)),
            ("plain_icon", on(self.plain_icon)),
            ("replace_clock", on(self.replace_clock)),
            ("clock_24h", on(self.hour24)),
            ("weather", on(self.weather)),
            ("weather_city", self.city.map_or_else(|| "auto".to_string(), CityId::text)),
            ("clock_weather", on(self.clock_weather)),
            ("welcomed", on(self.welcomed)),
        ];
        let unknown = self.unknown.iter().map(|(k, v)| (k.as_str(), v.clone()));
        known.into_iter().chain(unknown).map(|(k, v)| format!("{k} = {v}\r\n")).collect()
    }

    pub fn apply(&mut self, change: Change) {
        let c = &mut self.chime;
        match change {
            Change::Chime(b) => c.enabled = b,
            Change::HalfHour(b) => c.half_hour = b,
            Change::Sound(s) => c.sound = s,
            Change::Volume(v) => c.volume = v.clamp(1, 100),
            Change::Quiet(b) => c.quiet = b,
            Change::QuietFrom(m) => c.quiet_from = m % DAY,
            Change::QuietTo(m) => c.quiet_to = m % DAY,
            Change::Workdays(b) => c.workdays_only = b,
            Change::MuteFullscreen(b) => c.mute_fullscreen = b,
            Change::MuteLocked(b) => c.mute_locked = b,
            Change::ChimePopup(b) => c.popup = b,
            Change::Hotkey(h) => self.hotkey = h.filter(|h| h.is_allowed()),
            Change::SundayFirst(b) => self.sunday_first = b,
            Change::PlainIcon(b) => self.plain_icon = b,
            Change::ReplaceClock(b) => self.replace_clock = b,
            Change::Hour24(b) => self.hour24 = b,
            Change::Weather(b) => self.weather = b,
            Change::City(c) => self.city = c.filter(|c| c.location().is_some()),
            Change::ClockWeather(b) => self.clock_weather = b,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = Settings::default();
        assert_eq!(Settings::parse(&s.to_text()), s);
        s.chime = Rules {
            enabled: false,
            half_hour: true,
            sound: Sound::BellVoice,
            volume: 1,
            quiet: false,
            quiet_from: 23 * 60 + 59,
            quiet_to: 0,
            workdays_only: true,
            mute_fullscreen: false,
            mute_locked: false,
            popup: false,
        };
        (s.hotkey, s.sunday_first, s.plain_icon, s.welcomed) = (None, true, true, true);
        assert_eq!(Settings::parse(&s.to_text()), s);
        s.hotkey = Hotkey::parse("Ctrl+Shift+F12");
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn one_bad_line_does_not_affect_the_rest() {
        let text = "\u{FEFF}# 注释\n[x]\nchime_volume = 900\nchime_quiet_from = 25:00\n没有等号\n\
                    chime_sound=cuckoo\n  chime = OFF?\nchime_half_hour = on\n=\nhotkey = Alt+F4\n";
        let s = Settings::parse(text);
        let d = Settings::default();
        assert_eq!(s.chime.volume, d.chime.volume);
        assert_eq!(s.chime.quiet_from, d.chime.quiet_from);
        assert_eq!(s.chime.enabled, d.chime.enabled);
        assert_eq!(s.hotkey, d.hotkey);
        assert_eq!(s.chime.sound, Sound::Cuckoo);
        assert!(s.chime.half_hour);
    }

    #[test]
    fn unknown_keys_survive() {
        let s = Settings::parse("future_key = 1\nchime = off\nfuture_key = 2\n");
        let again = Settings::parse(&s.to_text());
        assert!(again.to_text().contains("future_key = 2"));
        assert!(!again.to_text().contains("future_key = 1"));
        assert_eq!(again, s);
    }

    #[test]
    fn garbage_gives_defaults() {
        for text in ["", "\0\0\0", "====", "chime", "\u{FEFF}"] {
            assert_eq!(Settings::parse(text), Settings::default());
        }
    }

    // 任何改动之后，存盘再读回来都不变
    #[test]
    fn every_change_survives_saving() {
        let changes = [
            Change::Chime(false),
            Change::HalfHour(true),
            Change::Sound(Sound::Cuckoo),
            Change::Volume(0),
            Change::Volume(500),
            Change::Quiet(false),
            Change::QuietFrom(DAY + 30),
            Change::QuietTo(DAY - 30),
            Change::Workdays(true),
            Change::MuteFullscreen(false),
            Change::MuteLocked(false),
            Change::ChimePopup(false),
            Change::Sound(Sound::BellVoice),
            Change::Hotkey(None),
            Change::Hotkey(Hotkey::parse("Ctrl+Shift+9")),
            Change::SundayFirst(true),
            Change::PlainIcon(true),
            Change::ReplaceClock(false),
            Change::Hour24(false),
            Change::Weather(false),
            Change::City(CityId::parse("江苏/南京")),
            Change::City(Some(CityId { province: 200, city: 200 })),
            Change::ClockWeather(true),
        ];
        for c in changes {
            let mut s = Settings::default();
            s.apply(c);
            assert_eq!(Settings::parse(&s.to_text()), s, "{c:?}");
        }
    }
}
