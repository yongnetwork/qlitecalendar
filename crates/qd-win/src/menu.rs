//! 托盘右键菜单。

use std::ptr::null;

use qd_core::chime::Sound;
use qd_core::settings::{Change, Skin};
use qd_ui::{Prefs, Update};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, TrackPopupMenu, HMENU,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_NULL,
};

use crate::util::{stop_flashing, take_foreground, wide};

pub const VOLUMES: [u32; 4] = [100, 75, 50, 25];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    Settings,
    Change(Change),
    Preview,
    /// 系统的日期和时间设置
    DateTime,
    Update,
    Exit,
}

enum Item {
    Separator,
    Entry { label: String, command: Command, checked: bool, enabled: bool },
    Sub { label: &'static str, items: Vec<Item> },
}

fn entry(label: impl Into<String>, command: Command, checked: bool) -> Item {
    Item::Entry { label: label.into(), command, checked, enabled: true }
}

fn change(label: impl Into<String>, change: Change, checked: bool) -> Item {
    entry(label, Command::Change(change), checked)
}

fn time(minute: u32) -> String {
    format!("{}:{:02}", minute / 60, minute % 60)
}

fn build(prefs: &Prefs) -> Vec<Item> {
    let r = &prefs.settings.chime;
    let sounds = Sound::ALL
        .into_iter()
        .map(|s| {
            let usable = !s.speaks() || prefs.status.has_voice;
            let note = if usable { "" } else { "（系统没有中文语音）" };
            Item::Entry {
                label: format!("{}{note}", s.label()),
                command: Command::Change(Change::Sound(s)),
                checked: r.sound == s,
                enabled: usable,
            }
        })
        .collect();
    let volumes = VOLUMES
        .into_iter()
        .map(|v| change(format!("{v}%"), Change::Volume(v), r.volume == v))
        .collect();
    let quiet = format!("免打扰 {}–{}", time(r.quiet_from), time(r.quiet_to));
    let options = vec![
        change("每小时", Change::HalfHour(false), !r.half_hour),
        change("每半小时", Change::HalfHour(true), r.half_hour),
        Item::Separator,
        Item::Sub { label: "声音", items: sounds },
        Item::Sub { label: "音量", items: volumes },
        change("屏幕中间显示时间", Change::ChimePopup(!r.popup), r.popup),
        Item::Separator,
        change(quiet, Change::Quiet(!r.quiet), r.quiet),
        change("仅工作日（按调休）", Change::Workdays(!r.workdays_only), r.workdays_only),
        change("全屏时静音", Change::MuteFullscreen(!r.mute_fullscreen), r.mute_fullscreen),
        change("锁屏时静音", Change::MuteLocked(!r.mute_locked), r.mute_locked),
    ];
    let skins = Skin::ALL
        .into_iter()
        .map(|k| change(k.label(), Change::Skin(k), prefs.settings.skin == k))
        .collect();
    let mut items = vec![
        entry("打开日历", Command::Open, false),
        Item::Separator,
        change("整点报时", Change::Chime(!r.enabled), r.enabled),
        Item::Sub { label: "报时设置", items: options },
        entry("试听", Command::Preview, false),
        Item::Separator,
        Item::Sub { label: "皮肤", items: skins },
        entry("调整日期和时间", Command::DateTime, false),
        entry("设置…", Command::Settings, false),
    ];
    if let Update::Available(v) = &prefs.status.update {
        items.push(entry(format!("下载新版本 {v}"), Command::Update, false));
    }
    items.push(entry("退出", Command::Exit, false));
    items
}

/// 建立菜单，命令编号是在 commands 里的位置加一。子菜单归父菜单所有，一起销毁。
unsafe fn create(items: &[Item], commands: &mut Vec<Command>) -> HMENU {
    let menu = CreatePopupMenu();
    for item in items {
        match item {
            Item::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
            Item::Sub { label, items } => {
                let sub = create(items, commands);
                AppendMenuW(menu, MF_POPUP, sub as usize, wide(label).as_ptr())
            }
            Item::Entry { label, command, checked, enabled } => {
                commands.push(*command);
                let check = if *checked { MF_CHECKED } else { 0 };
                let gray = if *enabled { 0 } else { MF_GRAYED };
                let flags = MF_STRING | check | gray;
                AppendMenuW(menu, flags, commands.len(), wide(label).as_ptr())
            }
        };
    }
    menu
}

pub fn show(hwnd: HWND, prefs: &Prefs) -> Option<Command> {
    let items = build(prefs);
    let mut commands = Vec::new();
    // SAFETY: 菜单在本函数内创建并销毁；hwnd 属于当前线程。
    unsafe {
        let menu = create(&items, &mut commands);
        if menu.is_null() {
            return None;
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // 先置前台、最后补一条空消息，否则点菜单外面菜单不会消失（系统的老问题）
        take_foreground(hwnd);
        let flags = TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY;
        let id = TrackPopupMenu(menu, flags, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        stop_flashing(hwnd);
        DestroyMenu(menu);
        commands.get((id as usize).wrapping_sub(1)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flatten(items: &[Item]) -> Vec<(String, Command, bool, bool)> {
        items
            .iter()
            .flat_map(|i| match i {
                Item::Separator => vec![],
                Item::Sub { items, .. } => flatten(items),
                Item::Entry { label, command, checked, enabled } => {
                    vec![(label.clone(), *command, *checked, *enabled)]
                }
            })
            .collect()
    }

    fn prefs(has_voice: bool) -> Prefs {
        let mut p = Prefs::default();
        p.status.has_voice = has_voice;
        p
    }

    // 每一项点下去之后，重新打开菜单，同一个位置的勾选状态要反映出来
    #[test]
    fn every_change_shows_up_as_checked_state() {
        let before = flatten(&build(&prefs(true)));
        for (i, (label, command, was, _)) in before.iter().enumerate() {
            let Command::Change(c) = command else { continue };
            let mut p = prefs(true);
            p.settings.apply(*c);
            let after = &flatten(&build(&p))[i];
            let choice = matches!(
                c,
                Change::HalfHour(_) | Change::Sound(_) | Change::Volume(_) | Change::Skin(_)
            );
            assert_eq!(after.2, choice || !was, "{label}");
        }
    }

    #[test]
    fn voice_is_disabled_without_a_chinese_voice() {
        let items = flatten(&build(&prefs(false)));
        let voice = Command::Change(Change::Sound(Sound::Voice));
        let voice = items.iter().find(|x| x.1 == voice).unwrap();
        assert!(!voice.3 && voice.0.contains("没有中文语音"));
    }

    #[test]
    fn update_entry_appears_only_when_there_is_one() {
        let mut p = prefs(true);
        let has = |p: &Prefs| flatten(&build(p)).iter().any(|x| x.1 == Command::Update);
        assert!(!has(&p));
        p.status.update = Update::Available("0.2.0".into());
        assert!(has(&p));
        assert_eq!(flatten(&build(&p)).last().unwrap().1, Command::Exit);
    }
}
