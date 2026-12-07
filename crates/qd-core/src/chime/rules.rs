use super::Slot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// 叮咚
    Bell,
    /// 几点叫几声
    Cuckoo,
    /// 系统中文语音
    Voice,
    /// 先叮咚，再念时间
    BellVoice,
}

impl Sound {
    pub const ALL: [Sound; 4] = [Sound::Bell, Sound::Cuckoo, Sound::Voice, Sound::BellVoice];

    /// 写进设置文件和子进程参数的名字
    pub fn id(self) -> &'static str {
        match self {
            Sound::Bell => "bell",
            Sound::Cuckoo => "cuckoo",
            Sound::Voice => "voice",
            Sound::BellVoice => "bell_voice",
        }
    }

    pub fn from_id(id: &str) -> Option<Sound> {
        Sound::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Sound::Bell => "钟声",
            Sound::Cuckoo => "布谷鸟",
            Sound::Voice => "语音",
            Sound::BellVoice => "钟声+语音",
        }
    }

    /// 要用到系统中文语音
    pub fn speaks(self) -> bool {
        matches!(self, Sound::Voice | Sound::BellVoice)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    pub enabled: bool,
    /// 半点也报
    pub half_hour: bool,
    pub sound: Sound,
    /// 1–100
    pub volume: u32,
    pub quiet: bool,
    /// 免打扰起止，一天中的第几分钟。可以跨零点
    pub quiet_from: u32,
    pub quiet_to: u32,
    pub workdays_only: bool,
    pub mute_fullscreen: bool,
    pub mute_locked: bool,
    /// 报时的同时在屏幕中间显示时间
    pub popup: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            enabled: true,
            half_hour: false,
            sound: Sound::Bell,
            volume: 50,
            quiet: true,
            quiet_from: 22 * 60,
            quiet_to: 8 * 60,
            workdays_only: false,
            mute_fullscreen: true,
            mute_locked: true,
            popup: true,
        }
    }
}

/// 到点那一刻的环境
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// 按调休判断
    pub workday: bool,
    /// 全屏游戏、视频或演示
    pub fullscreen: bool,
    pub locked: bool,
}

impl Rules {
    /// 起点算在内，终点不算：22:00–08:00 时，22 点不报，8 点报
    pub fn in_quiet_hours(&self, minute: u32) -> bool {
        let (from, to) = (self.quiet_from, self.quiet_to);
        self.quiet
            && if from <= to { (from..to).contains(&minute) } else { minute >= from || minute < to }
    }

    pub fn allows(&self, slot: Slot, context: Context) -> bool {
        self.enabled
            && (slot.minute == 0 || self.half_hour)
            && !self.in_quiet_hours(slot.hour * 60 + slot.minute)
            && (!self.workdays_only || context.workday)
            && !(self.mute_fullscreen && context.fullscreen)
            && !(self.mute_locked && context.locked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Date;

    fn slot(hour: u32, minute: u32) -> Slot {
        Slot { date: Date::new(2026, 11, 30), hour, minute }
    }

    const WORK: Context = Context { workday: true, fullscreen: false, locked: false };

    #[test]
    fn quiet_hours_cross_midnight() {
        let r = Rules::default();
        let heard: Vec<u32> = (0..24).filter(|&h| r.allows(slot(h, 0), WORK)).collect();
        assert_eq!(heard, (8..22).collect::<Vec<_>>());
    }

    #[test]
    fn quiet_hours_within_a_day() {
        let r = Rules { quiet_from: 12 * 60, quiet_to: 14 * 60, ..Rules::default() };
        let muted: Vec<u32> = (0..24).filter(|&h| !r.allows(slot(h, 0), WORK)).collect();
        assert_eq!(muted, [12, 13]);
    }

    #[test]
    fn equal_bounds_mean_no_quiet_time() {
        let r = Rules { quiet_from: 480, quiet_to: 480, ..Rules::default() };
        assert!((0..24).all(|h| r.allows(slot(h, 0), WORK)));
    }

    #[test]
    fn half_hours_only_when_wanted() {
        let mut r = Rules::default();
        assert!(!r.allows(slot(9, 30), WORK));
        r.half_hour = true;
        assert!(r.allows(slot(9, 30), WORK));
        // 21:30 在免打扰之前，22:00 之后都不报
        assert!(r.allows(slot(21, 30), WORK) && !r.allows(slot(22, 30), WORK));
        assert!(!r.allows(slot(7, 30), WORK) && r.allows(slot(8, 0), WORK));
    }

    #[test]
    fn each_condition_mutes_only_when_enabled() {
        let on = Rules { workdays_only: true, ..Rules::default() };
        let off = Rules { mute_fullscreen: false, mute_locked: false, ..Rules::default() };
        for context in [
            Context { workday: false, ..WORK },
            Context { fullscreen: true, ..WORK },
            Context { locked: true, ..WORK },
        ] {
            assert!(!on.allows(slot(9, 0), context), "{context:?}");
            assert!(off.allows(slot(9, 0), context), "{context:?}");
        }
        let disabled = Rules { enabled: false, ..off };
        assert!(!disabled.allows(slot(9, 0), WORK));
    }

    #[test]
    fn sound_ids_round_trip() {
        for s in Sound::ALL {
            assert_eq!(Sound::from_id(s.id()), Some(s));
        }
        assert_eq!(Sound::from_id("x"), None);
    }
}
