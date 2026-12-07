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

impl Theme {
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
        for t in [LIGHT, DARK] {
            for bg in [t.background, t.backdrop, t.hover] {
                for c in [t.text, t.faint, t.weekend, t.festival, t.good, t.work, t.bad] {
                    assert!(contrast(c, bg) >= 4.0, "{c:?} on {bg:?}: {}", contrast(c, bg));
                }
            }
            assert!(contrast(t.on_accent, t.accent) >= 4.5);
        }
    }
}
