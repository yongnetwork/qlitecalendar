//! 报时时屏幕中间的时间卡片：只有大字时间，不放标题、日期（用户要求）。
//! 淡入、停留、淡出，然后自己消失。

use crate::display_list::{Align, Cmd, DisplayList};
use crate::geometry::Rect;
use crate::theme::Theme;

/// 逻辑像素
pub const SIZE: (f32, f32) = (300.0, 116.0);
/// 时间那一行的高度，在卡片里上下居中
const LINE: f32 = 80.0;
const FADE_IN: u64 = 200;
/// 完全显示的时长，够放完"钟声+语音"
const HOLD: u64 = 6000;
const FADE_OUT: u64 = 600;
/// 淡入淡出时每帧间隔
const FRAME: u64 = 16;

pub fn paint(hour: u32, minute: u32, theme: &Theme, border: bool) -> DisplayList {
    let (w, h) = SIZE;
    let mut cmds = Vec::new();
    if border {
        let rect = Rect::new(0.0, 0.0, w, h);
        cmds.push(Cmd::Stroke { rect, radius: 0.0, width: 1.0, color: theme.border });
    }
    cmds.push(Cmd::Text {
        rect: Rect::new(0.0, (h - LINE) / 2.0, w, LINE),
        text: format!("{hour:02}:{minute:02}"),
        size: 64.0,
        bold: true,
        color: theme.text,
        align: Align::Center,
    });
    DisplayList { size: SIZE, background: theme.background, cmds }
}

/// 出现后第 ms 毫秒：不透明度（0–255），以及多久之后再来问。None 是该关了
pub fn frame(ms: u64) -> Option<(u8, u64)> {
    let ratio = |part: u64, whole: u64| (part * 255 / whole) as u8;
    let out = FADE_IN + HOLD;
    if ms < FADE_IN {
        Some((ratio(ms, FADE_IN), FRAME))
    } else if ms < out {
        Some((255, out - ms))
    } else if ms < out + FADE_OUT {
        let left = out + FADE_OUT - ms;
        Some((ratio(left, FADE_OUT), FRAME.min(left)))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::text_width;
    use crate::theme::{DARK, LIGHT};

    fn texts(list: &DisplayList) -> Vec<(String, f32, Rect)> {
        let f = |c: &Cmd| match c {
            Cmd::Text { text, size, rect, .. } => Some((text.clone(), *size, *rect)),
            _ => None,
        };
        list.cmds.iter().filter_map(f).collect()
    }

    fn words(hour: u32, minute: u32) -> Vec<String> {
        texts(&paint(hour, minute, &LIGHT, false)).into_iter().map(|t| t.0).collect()
    }

    #[test]
    fn shows_only_the_time() {
        assert_eq!(words(15, 0), ["15:00"]);
        assert_eq!(words(9, 30), ["09:30"]);
    }

    #[test]
    fn everything_fits() {
        for theme in [LIGHT, DARK] {
            for (text, size, rect) in texts(&paint(23, 30, &theme, true)) {
                assert!(text_width(&text, size) <= rect.w - 24.0, "{text}");
                assert!(rect.y >= 12.0 && rect.y + rect.h <= SIZE.1 - 12.0, "{text}");
                // 上下留白一样
                assert_eq!(rect.y, SIZE.1 - rect.y - rect.h);
            }
        }
    }

    #[test]
    fn border_only_when_asked() {
        let stroked =
            |b| paint(8, 0, &LIGHT, b).cmds.iter().any(|c| matches!(c, Cmd::Stroke { .. }));
        assert!(stroked(true) && !stroked(false));
    }

    #[test]
    fn fades_in_holds_and_fades_out() {
        assert_eq!(frame(0), Some((0, FRAME)));
        assert!(frame(100).unwrap().0 > 100 && frame(100).unwrap().0 < 155);
        assert_eq!(frame(FADE_IN), Some((255, HOLD)));
        assert_eq!(frame(FADE_IN + 1000), Some((255, HOLD - 1000)));
        let end = FADE_IN + HOLD + FADE_OUT;
        assert!(frame(end - 300).unwrap().0 < 255);
        assert_eq!(frame(end - 5), Some((2, 5)));
        assert_eq!(frame(end), None);
        assert_eq!(frame(u64::MAX / 512), None);
        // 不透明度先升后降，不会跳回去
        let alphas: Vec<u8> = (0..end).step_by(10).map(|ms| frame(ms).unwrap().0).collect();
        let peak = alphas.iter().position(|a| *a == 255).unwrap();
        assert!(alphas[..=peak].windows(2).all(|w| w[0] <= w[1]));
        assert!(alphas[peak..].windows(2).all(|w| w[0] >= w[1]));
    }
}
