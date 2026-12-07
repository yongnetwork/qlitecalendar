//! 用 GDI 把绘制指令画到内存位图。GDI 每个窗口程序本来就加载了，不增加任何 DLL。

use std::ptr::{null, null_mut};

use qd_ui::{Align, Cmd, Color, DisplayList, Rect};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, ExtTextOutW,
    GdiFlush, GetGlyphIndicesW, GetTextMetricsW, IntersectClipRect, RestoreDC, SaveDC,
    SelectObject, SetBkMode, SetTextAlign, SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, ETO_GLYPH_INDEX, HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, SRCCOPY,
    TA_CENTER, TA_LEFT, TA_RIGHT, TEXTMETRICW, TRANSPARENT,
};

use crate::raster::{blend, Canvas, Clip};
use crate::util::wide;

pub const FONT: &str = "Microsoft YaHei UI";

/// 从上到下排列的 32 位内存位图，连同选入它的 DC。
pub struct Dib {
    pub dc: HDC,
    pub bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub width: i32,
    pub height: i32,
}

impl Dib {
    pub fn new(width: i32, height: i32) -> Option<Dib> {
        if width <= 0 || height <= 0 {
            return None;
        }
        // SAFETY: 创建失败都有检查；bits 指向的内存由 bitmap 持有，随 Dib 一起释放。
        unsafe {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = width;
            bi.bmiHeader.biHeight = -height;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Dib { dc, bitmap, old, bits: bits.cast(), width, height })
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: bits 有 width*height 个像素；先 GdiFlush，保证 GDI 的绘制已经落到内存。
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
        }
    }

    /// # Safety
    /// dc 必须是有效的设备上下文。
    pub unsafe fn blit_to(&self, dc: HDC) {
        BitBlt(dc, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: 句柄由本对象创建；先换回原位图再删除。
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

pub fn create_font(px: i32, bold: bool, quality: u32) -> HFONT {
    let weight = if bold { 700 } else { 400 };
    // SAFETY: 字体名是以 0 结尾的 UTF-16 字符串。
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            u32::from(OUT_DEFAULT_PRECIS),
            u32::from(CLIP_DEFAULT_PRECIS),
            quality,
            0,
            wide(FONT).as_ptr(),
        )
    }
}

/// 一次绘制用到的字体，用完统一删除。字号种类很少，线性查找即可。
struct Fonts {
    quality: u32,
    list: Vec<(i32, bool, HFONT)>,
}

impl Fonts {
    fn get(&mut self, px: i32, bold: bool) -> HFONT {
        if let Some(f) = self.list.iter().find(|f| f.0 == px && f.1 == bold) {
            return f.2;
        }
        let font = create_font(px, bold, self.quality);
        self.list.push((px, bold, font));
        font
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in &self.list {
            // SAFETY: 此时字体已不在任何 DC 里。
            unsafe { DeleteObject(f.2) };
        }
    }
}

/// COLORREF 是 0x00BBGGRR
fn colorref(c: Color) -> u32 {
    (c.0 & 0xFF) << 16 | (c.0 & 0xFF00) | c.0 >> 16
}

/// 逻辑坐标的范围换算成像素范围，向外取整；文字的笔画可能略微伸出矩形，多留两个像素。
pub fn pixel_clip(dib: &Dib, area: Rect, scale: f32) -> Clip {
    const BLEED: i32 = 2;
    let (w, h) = (dib.width, dib.height);
    [
        ((area.x * scale).floor() as i32 - BLEED).clamp(0, w),
        ((area.y * scale).floor() as i32 - BLEED).clamp(0, h),
        (((area.x + area.w) * scale).ceil() as i32 + BLEED).clamp(0, w),
        (((area.y + area.h) * scale).ceil() as i32 + BLEED).clamp(0, h),
    ]
}

/// 只画 area 范围内的内容，范围外的像素保持不变。
pub fn draw(dib: &mut Dib, list: &DisplayList, scale: f32, area: Rect) {
    let clip = pixel_clip(dib, area, scale);
    draw_on(dib, list, scale, clip, list.background.0, u32::from(CLEARTYPE_QUALITY));
}

/// 画成带透明度的画面，背景不透明度为 opacity，透出系统的毛玻璃。
/// GDI 不认识透明度，所以在黑底、白底上各画一遍，由两者之差反推每个像素的透明度。
/// ClearType 的三个分量覆盖率不同，没法合成一个透明度，这里改用灰度抗锯齿。
pub fn draw_translucent(dib: &mut Dib, list: &DisplayList, scale: f32, area: Rect, opacity: f32) {
    let clip = pixel_clip(dib, area, scale);
    let Some(mut white) = Dib::new(dib.width, dib.height) else {
        return draw(dib, list, scale, area);
    };
    let quality = u32::from(ANTIALIASED_QUALITY);
    let bg = |under: u32| blend(under, list.background.0, opacity);
    draw_on(dib, list, scale, clip, bg(0x000000), quality);
    draw_on(&mut white, list, scale, clip, bg(0xFFFFFF), quality);
    let width = dib.width;
    let [left, top, right, bottom] = clip;
    let (on_black, on_white) = (dib.pixels(), white.pixels());
    for y in top..bottom {
        for x in left..right {
            let i = (y * width + x) as usize;
            let channel = |shift: u32| {
                let (b, w) = (on_black[i] >> shift & 0xFF, on_white[i] >> shift & 0xFF);
                (b, 255 - w.saturating_sub(b))
            };
            let c = [channel(16), channel(8), channel(0)];
            // 预乘格式要求颜色不超过透明度
            let a = c.iter().map(|x| x.1.max(x.0)).max().unwrap_or(255);
            on_black[i] = a << 24 | c[0].0 << 16 | c[1].0 << 8 | c[2].0;
        }
    }
}

fn draw_on(dib: &mut Dib, list: &DisplayList, scale: f32, clip: Clip, bg: u32, quality: u32) {
    let [left, top, right, bottom] = clip;
    if left >= right || top >= bottom {
        return;
    }
    let width = dib.width;
    fn canvas(dib: &mut Dib, width: i32, clip: Clip) -> Canvas<'_> {
        Canvas { pixels: dib.pixels(), width, clip }
    }
    canvas(dib, width, clip).clear(bg);
    // 先画图形，再画文字：界面里没有图形盖在文字上面的情况
    let mut texts: Vec<(i32, bool, u32, Align, &Rect, &str)> = Vec::new();
    for cmd in &list.cmds {
        let b = pixel_clip(dib, cmd.bounds(), scale);
        if b[0] >= right || b[2] <= left || b[1] >= bottom || b[3] <= top {
            continue;
        }
        let px = |r: &Rect| [r.x, r.y, r.w, r.h].map(|v| v * scale);
        match cmd {
            Cmd::Fill { rect, radius, color } => {
                // 直角矩形对齐到整像素，分隔线才不会发虚
                let r = if *radius > 0.0 { px(rect) } else { snap(rect, scale) };
                canvas(dib, width, clip).fill(r, radius * scale, color.0);
            }
            Cmd::Stroke { rect, radius, width: w, color } => {
                let r = if *radius > 0.0 { px(rect) } else { snap(rect, scale) };
                let w = if *radius > 0.0 { w * scale } else { (w * scale).round().max(1.0) };
                canvas(dib, width, clip).stroke(r, radius * scale, w, color.0);
            }
            Cmd::Line { from, to, width: w, color } => {
                let (a, b) = ([from.x, from.y], [to.x, to.y]);
                let (a, b) = (a.map(|v| v * scale), b.map(|v| v * scale));
                canvas(dib, width, clip).line(a, b, w * scale, color.0);
            }
            Cmd::Text { rect, text, size, bold, color, align } => {
                let size = (size * scale).round() as i32;
                texts.push((size, *bold, colorref(*color), *align, rect, text));
            }
        }
    }
    // 切换字体、颜色比画字本身还慢，相同的排在一起（实测快一倍多）
    texts.sort_by_key(|t| (t.0, t.1, t.2, t.3 as u8));

    let mut fonts = Fonts { quality, list: Vec::new() };
    let mut current = (0, false);
    let mut height = 0;
    // SAFETY: dc 有效；退出前 RestoreDC 换回原字体和裁剪区，Fonts 才能安全删除。
    unsafe {
        let saved = SaveDC(dib.dc);
        IntersectClipRect(dib.dc, left, top, right, bottom);
        SetBkMode(dib.dc, TRANSPARENT as i32);
        let mut last = None;
        for (size, bold, color, align, rect, text) in texts {
            if current != (size, bold) {
                current = (size, bold);
                SelectObject(dib.dc, fonts.get(size, bold));
                let mut tm: TEXTMETRICW = std::mem::zeroed();
                GetTextMetricsW(dib.dc, &mut tm);
                height = tm.tmHeight;
            }
            let rc = to_px(rect, scale);
            let (x, ta) = match align {
                Align::Left => (rc.left, TA_LEFT),
                Align::Center => ((rc.left + rc.right) / 2, TA_CENTER),
                Align::Right => (rc.right, TA_RIGHT),
            };
            if last != Some((color, ta)) {
                last = Some((color, ta));
                SetTextColor(dib.dc, color);
                SetTextAlign(dib.dc, ta);
            }
            text_out(dib.dc, x, rc.top + (rc.bottom - rc.top - height) / 2, text);
        }
        RestoreDC(dib.dc, saved);
    }
}

/// 单行文字。直接给字形编号，省去系统的复杂文字排版（中文和数字用不着，却占大半时间）。
/// 字体里没有的字，退回普通输出，让系统换别的字体显示。
///
/// # Safety
/// dc 有效且已选入字体。
unsafe fn text_out(dc: HDC, x: i32, y: i32, text: &str) {
    /// wingdi.h 里的 GGI_MARK_NONEXISTING_GLYPHS，windows-sys 没有收录
    const GGI_MARK_NONEXISTING: u32 = 1;
    const MISSING: u16 = 0xFFFF;
    let chars: Vec<u16> = text.encode_utf16().collect();
    let mut glyphs = vec![MISSING; chars.len()];
    let n = chars.len() as i32;
    let got = GetGlyphIndicesW(dc, chars.as_ptr(), n, glyphs.as_mut_ptr(), GGI_MARK_NONEXISTING);
    let all = got == n as u32 && !glyphs.contains(&MISSING);
    let (data, flags) = if all { (&glyphs, ETO_GLYPH_INDEX) } else { (&chars, 0) };
    ExtTextOutW(dc, x, y, flags, null(), data.as_ptr(), n as u32, null());
}
fn to_px(r: &Rect, scale: f32) -> RECT {
    let px = |v: f32| (v * scale).round() as i32;
    RECT { left: px(r.x), top: px(r.y), right: px(r.x + r.w), bottom: px(r.y + r.h) }
}

/// 对齐到整像素，至少一个像素厚
fn snap(r: &Rect, scale: f32) -> [f32; 4] {
    let p = to_px(r, scale);
    let (w, h) = ((p.right - p.left).max(1), (p.bottom - p.top).max(1));
    [p.left, p.top, w, h].map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS,
    };

    use qd_core::calendar::Holidays;
    use qd_core::Date;
    use qd_ui::layout::Mode;
    use qd_ui::theme::{DARK, LIGHT};
    use qd_ui::view::Page;
    use qd_ui::{paint, Clock, Key, Point, View};

    const CLOCK: Clock = Clock { hour: 15, minute: 42, second: 8 };

    fn view(y: i32, m: u32, d: u32, mode: Mode) -> View {
        View::new(Date::new(y, m, d), CLOCK, mode, qd_ui::Prefs::default())
    }

    fn sample() -> DisplayList {
        paint(&view(2026, 11, 30, Mode::Medium), &Holidays::default(), &LIGHT, true)
    }

    fn full(list: &DisplayList) -> Rect {
        Rect::new(0.0, 0.0, list.size.0, list.size.1)
    }

    fn dib_for(list: &DisplayList, scale: f32) -> Dib {
        let px = |v: f32| (v * scale).round() as i32;
        Dib::new(px(list.size.0), px(list.size.1)).unwrap()
    }

    fn rgb(dib: &mut Dib) -> Vec<u32> {
        dib.pixels().iter().map(|p| p & 0xFFFFFF).collect()
    }

    fn save_bmp(dib: &mut Dib, name: &str) {
        let (w, h) = (dib.width, dib.height);
        let px = dib.pixels();
        let mut f: Vec<u8> = b"BM".to_vec();
        let head = [54 + px.len() as i32 * 4, 0, 54, 40, w, -h, 1 | 32 << 16, 0];
        head.iter().for_each(|v| f.extend(v.to_le_bytes()));
        f.extend([0; 20]);
        px.iter().for_each(|p| f.extend(p.to_le_bytes()));
        std::fs::write(format!("../../target/view-{name}.bmp"), f).unwrap();
    }

    // 人工检查用：cargo test -p qd-win dump_views -- --ignored，写到 target\view-*.bmp
    #[test]
    #[ignore]
    fn dump_views() {
        let h = Holidays::default();
        let mut cases = Vec::new();
        for (name, theme) in [("light", &LIGHT), ("dark", &DARK)] {
            let mut v = view(2026, 10, 1, Mode::Roomy);
            v.key(Key::Right);
            let r = v.layout.rect(qd_ui::view::Hit::Cell(16), v.page);
            v.mouse_move(Point { x: r.x + 9.0, y: r.y + 9.0 });
            cases.push((format!("{name}-days"), v.clone(), theme));
            cases.push((format!("{name}-compact"), view(2027, 2, 6, Mode::Compact), theme));
            v.page = Page::Months;
            cases.push((format!("{name}-months"), v.clone(), theme));
            v.page = Page::Years;
            cases.push((format!("{name}-years"), v, theme));
            for (mode, tag) in
                [(Mode::Roomy, ""), (Mode::Medium, "-medium"), (Mode::Compact, "-compact")]
            {
                let mut v = view(2026, 12, 1, mode);
                v.prefs.status.version = "0.1.0";
                v.prefs.status.has_voice = true;
                v.prefs.status.autostart = true;
                v.prefs.status.hotkey_failed = mode == Mode::Compact;
                v.prefs.status.update = qd_ui::Update::Available("0.2.0".into());
                v.prefs.status.clock_supported = true;
                v.prefs.status.weather = Some(qd_core::weather::Weather {
                    city: "南京".into(),
                    text: "小雨".into(),
                    temp: 16,
                    range: Some((10, 23)),
                    humidity: Some(63),
                    wind: "东南风 ≤3级".into(),
                    district: "玄武区".into(),
                    precise: true,
                    ..Default::default()
                });
                cases.push((format!("{name}-weather{tag}"), v.clone(), theme));
                v.page = Page::Weather;
                cases.push((format!("{name}-auto{tag}"), v.clone(), theme));
                v.prefs.settings.city = qd_core::weather::CityId::parse("江苏/南京");
                cases.push((format!("{name}-region{tag}"), v.clone(), theme));
                v.page = Page::City(9);
                cases.push((format!("{name}-city{tag}"), v.clone(), theme));
                v.page = Page::Settings;
                v.focus = Some(6);
                cases.push((format!("{name}-settings{tag}"), v.clone(), theme));
                v.page = Page::Welcome;
                v.focus = None;
                cases.push((format!("{name}-welcome{tag}"), v, theme));
            }
        }
        for (name, v, theme) in &cases {
            let list = paint(v, &h, theme, true);
            for scale in [1.0, 1.5, 2.0] {
                let mut dib = dib_for(&list, scale);
                draw(&mut dib, &list, scale, full(&list));
                save_bmp(&mut dib, &format!("{name}-{}", (scale * 100.0) as i32));
            }
        }
    }

    /// 字体里没有的字（私用区、emoji）要能画，不能崩，也不能影响别的字
    #[test]
    fn missing_glyphs_fall_back() {
        for text in ["😀日历", "", "ไทย"] {
            let mut list = sample();
            list.cmds = vec![Cmd::Text {
                rect: Rect::new(10.0, 10.0, 200.0, 30.0),
                text: text.into(),
                size: 20.0,
                bold: false,
                color: Color(0x000000),
                align: Align::Left,
            }];
            let mut dib = dib_for(&list, 1.0);
            draw(&mut dib, &list, 1.0, full(&list));
            let inked = rgb(&mut dib).iter().any(|&p| p != 0xFFFFFF);
            assert_eq!(inked, !text.is_empty(), "{text}");
        }
    }

    /// 图形和文字分两批画的前提：任何图形都不在它前面的文字之上
    #[test]
    fn shapes_never_cover_earlier_text() {
        for mode in Mode::ALL {
            for page in [
                Page::Days,
                Page::Months,
                Page::Years,
                Page::Settings,
                Page::Welcome,
                Page::Weather,
                Page::City(9),
            ] {
                let mut v = view(2026, 10, 1, mode);
                v.page = page;
                v.focus = Some(1);
                v.hover = Some(qd_ui::view::Hit::Cell(5));
                let list = paint(&v, &Holidays::default(), &LIGHT, false);
                for (i, c) in list.cmds.iter().enumerate() {
                    let before = list.cmds[..i].iter();
                    let texts = before.filter(|x| matches!(x, Cmd::Text { .. }));
                    let hit = texts.filter(|x| x.bounds().intersects(&c.bounds()));
                    let shape = !matches!(c, Cmd::Text { .. });
                    assert!(!shape || hit.count() == 0, "{c:?}");
                }
            }
        }
    }

    #[test]
    fn colorref_swaps_red_and_blue() {
        assert_eq!(colorref(Color(0x112233)), 0x332211);
    }

    #[test]
    fn draws_background_text_and_fill() {
        let list = sample();
        let mut dib = dib_for(&list, 1.0);
        draw(&mut dib, &list, 1.0, full(&list));
        let px = rgb(&mut dib);
        assert_eq!(px[0], LIGHT.border.0);
        assert_eq!(px[360 * 2 + 2], 0xFFFFFF);
        assert!(px.iter().filter(|&&p| p == LIGHT.accent.0).count() > 500);
        // 时间那一带有深色文字
        assert!(px[360 * 16..360 * 50].iter().any(|&p| p & 0xFF < 0x60));
    }

    // 局部重画必须和整窗重画逐像素一致：随机操作，各种缩放
    #[test]
    fn partial_redraw_equals_full_redraw() {
        let h = Holidays::default();
        let mut seed = 7u32;
        let mut rnd = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let keys = [Key::Left, Key::Right, Key::Up, Key::Down, Key::PageUp, Key::PageDown];
        for (scale, theme, mode) in [
            (1.0, &LIGHT, Mode::Roomy),
            (1.25, &DARK, Mode::Roomy),
            (1.5, &LIGHT, Mode::Medium),
            (2.0, &DARK, Mode::Compact),
        ] {
            let mut v = view(2026, 9, 28, mode);
            let mut old = paint(&v, &h, theme, true);
            let mut live = dib_for(&old, scale);
            draw(&mut live, &old, scale, full(&old));
            let mut partial = 0;
            for step in 0..120 {
                let p = Point { x: rnd(360) as f32, y: rnd(old.size.1 as u32) as f32 };
                match rnd(10) {
                    0..=4 => _ = v.mouse_move(p),
                    5 => {
                        v.mouse_down(p);
                        v.mouse_up(p);
                    }
                    6 => _ = v.mouse_leave(),
                    7 => v.tick(v.today, Clock { second: rnd(60), ..CLOCK }),
                    8 => v.tick(v.today.add_days(1), CLOCK),
                    _ => _ = v.key(keys[rnd(6) as usize]),
                }
                // 走进设置、天气页之后要能出来，不然后面一直在那里打转
                if v.page.is_sheet() && rnd(3) == 0 {
                    v.key(Key::Escape);
                }
                let new = paint(&v, &h, theme, true);
                if let Some(area) = new.damage(&old) {
                    draw(&mut live, &new, scale, area);
                    partial += u32::from(area != full(&new));
                }
                let mut fresh = dib_for(&new, scale);
                draw(&mut fresh, &new, scale, full(&new));
                let (a, b) = (rgb(&mut live), rgb(&mut fresh));
                let diff = a.iter().zip(&b).position(|(x, y)| x != y);
                let at = diff.map(|i| (i as i32 % live.width, i as i32 / live.width));
                assert_eq!(at, None, "第 {step} 步，缩放 {scale}");
                old = new;
            }
            assert!(partial > 50, "大部分操作应当是局部重画，实际 {partial}");
        }
    }

    // 透明画面叠到任意底色上，应当等于直接画在那个底色上（误差来自取整和文字的伽马）
    #[test]
    fn translucent_composites_correctly() {
        for theme in [&LIGHT, &DARK] {
            let list = paint(&view(2026, 10, 1, Mode::Medium), &Holidays::default(), theme, false);
            let mut glass = dib_for(&list, 1.0);
            draw_translucent(&mut glass, &list, 1.0, full(&list), 0.8);
            let clip = pixel_clip(&glass, full(&list), 1.0);
            for under in [0x000000, 0xFFFFFF, 0x808080] {
                let mut visible = 0;
                let bg = blend(under, list.background.0, 0.8);
                let mut want = dib_for(&list, 1.0);
                draw_on(&mut want, &list, 1.0, clip, bg, u32::from(ANTIALIASED_QUALITY));
                for (g, w) in glass.pixels().iter().zip(want.pixels().iter()) {
                    let a = g >> 24;
                    for shift in [0, 8, 16] {
                        let (c, u) = (g >> shift & 0xFF, under >> shift & 0xFF);
                        assert!(c <= a, "预乘颜色超过透明度");
                        let got = c + u * (255 - a) / 255;
                        let error = got.abs_diff(w >> shift & 0xFF);
                        visible += u32::from(error > 8);
                        assert!(error <= 40, "{g:08x} {w:08x}");
                    }
                }
                // 彩色文字三个分量共用一个透明度，笔画边缘有零星偏差（实测最多 26 个）
                assert!(visible <= 100, "{visible} 个分量误差超过 8");
            }
            // 背景确实是半透明的
            assert!((200..=206).contains(&(glass.pixels()[360 * 3 + 3] >> 24)));
        }
    }

    #[test]
    fn repeated_draws_do_not_leak_gdi_objects() {
        let list = sample();
        // SAFETY: 查询本进程的计数。
        let count = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
        let run = || {
            let mut dib = dib_for(&list, 1.0);
            draw(&mut dib, &list, 1.0, full(&list));
            draw_translucent(&mut dib, &list, 1.0, Rect::new(0.0, 0.0, 50.0, 50.0), 0.8);
        };
        run();
        let before = count();
        (0..200).for_each(|_| run());
        // 其他测试线程可能同时持有少量对象
        assert!(count() <= before + 60, "{before} -> {}", count());
    }

    #[test]
    fn empty_size_is_rejected() {
        assert!(Dib::new(0, 10).is_none());
        assert!(Dib::new(10, -1).is_none());
    }

    #[test]
    fn area_outside_the_window_is_harmless() {
        let list = sample();
        let mut dib = dib_for(&list, 1.0);
        draw(&mut dib, &list, 1.0, Rect::new(900.0, 900.0, 10.0, 10.0));
        draw(&mut dib, &list, 1.0, Rect::new(-50.0, -50.0, 10.0, 10.0));
    }
}
