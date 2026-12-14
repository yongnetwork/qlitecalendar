use qd_core::settings::Skin;

use crate::display_list::Color;

/// 与小程序同一套品牌色
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// 内容的底色：卡片，或没有卡片时的整个窗口
    pub background: Color,
    /// 卡片之间露出来的底色
    pub backdrop: Color,
    pub border: Color,
    pub text: Color,
    /// 次要文字：农历、说明
    pub faint: Color,
    /// 非本月日期
    pub muted: Color,
    pub hover: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub weekend: Color,
    /// 节日、节气
    pub festival: Color,
    /// 放假、宜、吉
    pub good: Color,
    /// 调休上班
    pub work: Color,
    /// 忌
    pub bad: Color,
}

pub const LIGHT: Theme = Theme {
    background: Color(0xFFFFFF),
    backdrop: Color(0xEDF0F5),
    border: Color(0xD0D5DD),
    text: Color(0x1D2939),
    faint: Color(0x667085),
    muted: Color(0xB4BBC7),
    hover: Color(0xEEF1F6),
    accent: Color(0x1E3A8A),
    on_accent: Color(0xFFFFFF),
    weekend: Color(0xD92D20),
    festival: Color(0x2F56C4),
    good: Color(0x067647),
    work: Color(0xB54708),
    bad: Color(0xD92D20),
};

pub const DARK: Theme = Theme {
    background: Color(0x232528),
    backdrop: Color(0x151618),
    border: Color(0x3A3C42),
    text: Color(0xF2F4F7),
    faint: Color(0x9AA3B2),
    muted: Color(0x5C6370),
    hover: Color(0x2E3036),
    accent: Color(0x4467CC),
    on_accent: Color(0xFFFFFF),
    weekend: Color(0xFF8A80),
    festival: Color(0x8FB0FF),
    good: Color(0x47CD89),
    work: Color(0xFDB022),
    bad: Color(0xFF8A80),
};

/// 墨蓝：品牌色，就是浅色主题本身
pub const NAVY: Theme = LIGHT;

/// 中国红：暖白底、朱红强调
pub const RED: Theme = Theme {
    background: Color(0xFFFCFA),
    backdrop: Color(0xF6E9E6),
    border: Color(0xE7CFCA),
    text: Color(0x2B1A17),
    faint: Color(0x6E5A56),
    muted: Color(0xC4AEA9),
    hover: Color(0xF8ECE9),
    accent: Color(0xB71C1C),
    on_accent: Color(0xFFFFFF),
    weekend: Color(0xC62828),
    festival: Color(0x8A5A00),
    good: Color(0x067647),
    work: Color(0xA4500F),
    bad: Color(0xC62828),
};

/// 墨绿：淡绿灰底、深绿强调
pub const GREEN: Theme = Theme {
    background: Color(0xFBFDFB),
    backdrop: Color(0xE8F0EA),
    border: Color(0xC9D8CD),
    text: Color(0x1A2B22),
    faint: Color(0x5B6E62),
    muted: Color(0xAFC0B4),
    hover: Color(0xEBF3ED),
    accent: Color(0x1F5135),
    on_accent: Color(0xFFFFFF),
    weekend: Color(0xC8341F),
    festival: Color(0x2B6C8F),
    good: Color(0x067647),
    work: Color(0xA4500F),
    bad: Color(0xC8341F),
};

/// 纸张：暖米色底、棕色强调
pub const PAPER: Theme = Theme {
    background: Color(0xFBF6EC),
    backdrop: Color(0xEFE6D4),
    border: Color(0xDCCFB6),
    text: Color(0x3B2F22),
    faint: Color(0x6B5D4C),
    muted: Color(0xBDAE95),
    hover: Color(0xF2EADB),
    accent: Color(0x7A5230),
    on_accent: Color(0xFFFFFF),
    weekend: Color(0xB3261E),
    festival: Color(0x335C8C),
    good: Color(0x2F6B3A),
    work: Color(0xA4500F),
    bad: Color(0xB3261E),
};

/// 纯黑：黑底，省电屏、夜里看最暗
pub const BLACK: Theme = Theme {
    background: Color(0x0A0A0A),
    backdrop: Color(0x000000),
    border: Color(0x2A2A2A),
    text: Color(0xF5F5F5),
    faint: Color(0xA3A3A3),
    muted: Color(0x525252),
    hover: Color(0x1C1C1C),
    accent: Color(0x4467CC),
    on_accent: Color(0xFFFFFF),
    weekend: Color(0xFF8A80),
    festival: Color(0x8FB0FF),
    good: Color(0x47CD89),
    work: Color(0xFDB022),
    bad: Color(0xFF8A80),
};

/// 用户选的皮肤；"跟随系统"按系统的深浅色挑
pub fn of_skin(skin: Skin, system_light: bool) -> Theme {
    match skin {
        Skin::Auto if system_light => LIGHT,
        Skin::Auto => DARK,
        Skin::Navy => NAVY,
        Skin::Red => RED,
        Skin::Green => GREEN,
        Skin::Paper => PAPER,
        Skin::Black => BLACK,
    }
}

impl Theme {
    /// 深色底：窗口标题栏等系统部分也要用深色
    pub fn is_dark(&self) -> bool {
        let [r, g, b] = self.background.rgb();
        0.299 * r + 0.587 * g + 0.114 * b < 0.5
    }

    /// 系统的高对比度模式：只用系统给的几种颜色，不自作主张
    pub fn high_contrast(
        background: Color,
        text: Color,
        gray: Color,
        highlight: Color,
        on_highlight: Color,
    ) -> Theme {
        Theme {
            background,
            backdrop: background,
            border: text,
            text,
            faint: text,
            muted: gray,
            hover: background,
            accent: highlight,
            on_accent: on_highlight,
            weekend: text,
            festival: text,
            good: text,
            work: text,
            bad: text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 对比度
    fn contrast(a: Color, b: Color) -> f32 {
        let lum =
            |c: Color| {
                let [r, g, b] = c.rgb().map(|v| {
                    if v <= 0.03928 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                });
                0.2126 * r + 0.7152 * g + 0.0722 * b
            };
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable() {
        for t in [LIGHT, DARK, RED, GREEN, PAPER, BLACK] {
            for bg in [t.background, t.backdrop, t.hover] {
                for c in [t.text, t.faint, t.weekend, t.festival, t.good, t.work, t.bad] {
                    assert!(contrast(c, bg) >= 4.0, "{c:?} on {bg:?}: {}", contrast(c, bg));
                }
            }
            assert!(contrast(t.on_accent, t.accent) >= 4.5);
        }
    }

    #[test]
    fn every_skin_has_its_own_look() {
        let all: Vec<Theme> = Skin::ALL.into_iter().map(|k| of_skin(k, true)).collect();
        assert_eq!(of_skin(Skin::Auto, false), DARK);
        assert_eq!(of_skin(Skin::Navy, false), LIGHT, "固定皮肤不跟随系统");
        for (i, a) in all.iter().enumerate().skip(1) {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert!(DARK.is_dark() && BLACK.is_dark());
        assert!([LIGHT, RED, GREEN, PAPER].iter().all(|t| !t.is_dark()));
        // 卡片和间隙要分得开，不然宽松布局看不出卡片
        for t in [RED, GREEN, PAPER, BLACK] {
            assert_ne!(t.background, t.backdrop);
        }
    }
}
