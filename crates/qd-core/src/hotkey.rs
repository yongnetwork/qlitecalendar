//! 全局快捷键：Ctrl / Alt / Shift 的组合加一个字母、数字或功能键。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// 'A'–'Z'、'0'–'9'，或 1–12 表示 F1–F12
    pub key: u8,
}

/// 默认 Ctrl+Alt+C。不用 Alt+Shift 开头的：那是系统切换输入语言的快捷键。
pub const DEFAULT: Hotkey = Hotkey { ctrl: true, alt: true, shift: false, key: b'C' };

impl Hotkey {
    /// 只按一个键、或只加 Shift，会妨碍正常打字；只加 Alt 会和各程序的菜单打架
    pub fn is_allowed(self) -> bool {
        let key = matches!(self.key, b'A'..=b'Z' | b'0'..=b'9' | 1..=12);
        key && (self.ctrl || self.alt) && (self.ctrl as u8 + self.alt as u8 + self.shift as u8) >= 2
    }

    fn key_name(self) -> String {
        match self.key {
            n @ 1..=12 => format!("F{n}"),
            c => (c as char).to_string(),
        }
    }

    /// Ctrl+Alt+C
    pub fn text(self) -> String {
        let mods = [(self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")];
        let prefix: String = mods.iter().filter(|m| m.0).map(|m| m.1).collect();
        prefix + &self.key_name()
    }

    pub fn parse(text: &str) -> Option<Hotkey> {
        let mut h = Hotkey { ctrl: false, alt: false, shift: false, key: 0 };
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop()?.to_ascii_uppercase();
        for p in parts {
            match p.to_ascii_lowercase().as_str() {
                "ctrl" => h.ctrl = true,
                "alt" => h.alt = true,
                "shift" => h.shift = true,
                _ => return None,
            }
        }
        h.key = match key.as_bytes() {
            [c @ (b'A'..=b'Z' | b'0'..=b'9')] => *c,
            _ => key.strip_prefix('F')?.parse().ok().filter(|n| (1..=12).contains(n))?,
        };
        h.is_allowed().then_some(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_allowed_combination_round_trips() {
        let mut n = 0;
        for mods in 0..8u8 {
            for key in 0..=255u8 {
                let on = |bit| mods & bit != 0;
                let h = Hotkey { ctrl: on(1), alt: on(2), shift: on(4), key };
                if h.is_allowed() {
                    assert_eq!(Hotkey::parse(&h.text()), Some(h));
                    n += 1;
                }
            }
        }
        assert_eq!(n, 4 * 48);
    }

    #[test]
    fn rejects_unsafe_or_broken_text() {
        for t in [
            "",
            "C",
            "Shift+C",
            "Alt+C",
            "Ctrl+C",
            "Ctrl+Alt",
            "Ctrl+Alt+",
            "Ctrl+Alt+F13",
            "Ctrl+Alt+F0",
            "Win+Alt+C",
            "Ctrl+Alt+中",
            "Ctrl+Alt+CC",
            "Alt+F4",
        ] {
            assert_eq!(Hotkey::parse(t), None, "{t}");
        }
        assert_eq!(Hotkey::parse(" ctrl + alt + c "), Some(DEFAULT));
    }
}
