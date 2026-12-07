//! 托盘的日期图标：实心圆角方块，日期数字镂空，透出任务栏底色。

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, DeleteObject, DrawTextW, SelectObject, SetBkMode, SetTextColor,
    ANTIALIASED_QUALITY, DT_CENTER, DT_NOCLIP, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

use crate::raster::round_rect_coverage;
use crate::render_gdi::{create_font, Dib};

/// 深色任务栏用白色，浅色任务栏用品牌深蓝
fn color(light_taskbar: bool) -> u32 {
    if light_taskbar {
        0x1E3A8A
    } else {
        0xFFFFFF
    }
}

/// 返回 size×size 的 ARGB（非预乘）像素。plain 只画数字，不带方块底
fn pixels(day: u32, size: i32, light_taskbar: bool, plain: bool) -> Option<Vec<u32>> {
    // 画在三倍大的黑底上，不怕文字超出；再按实际笔迹范围居中
    let canvas = size * 3;
    let mut dib = Dib::new(canvas, canvas)?;
    let text: Vec<u16> = day.to_string().encode_utf16().collect();
    let font = create_font(
        (size as f32 * if plain { 0.75 } else { 0.70 }).round() as i32,
        true,
        ANTIALIASED_QUALITY.into(),
    );
    // SAFETY: dc 有效；字体用完换回并删除。
    unsafe {
        let old = SelectObject(dib.dc, font);
        SetBkMode(dib.dc, TRANSPARENT as i32);
        SetTextColor(dib.dc, 0xFFFFFF);
        let mut rc = RECT { left: 0, top: 0, right: canvas, bottom: canvas };
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP;
        DrawTextW(dib.dc, text.as_ptr(), text.len() as i32, &mut rc, flags);
        SelectObject(dib.dc, old);
        DeleteObject(font);
    }
    let coverage: Vec<u32> = dib.pixels().iter().map(|p| p >> 8 & 0xFF).collect();

    let ink = |i: usize| coverage[i] > 64;
    let n = canvas as usize;
    let cols: Vec<usize> = (0..n).filter(|&x| (0..n).any(|y| ink(y * n + x))).collect();
    let rows: Vec<usize> = (0..n).filter(|&y| (0..n).any(|x| ink(y * n + x))).collect();
    let (l, r) = (*cols.first()? as i32, *cols.last()? as i32 + 1);
    let (t, b) = (*rows.first()? as i32, *rows.last()? as i32 + 1);
    let (ox, oy) = ((l + r - size) / 2, (t + b - size) / 2);

    let side = size as f32;
    let rgb = color(light_taskbar);
    let mut out = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let body = round_rect_coverage(x, y, [0.0, 0.0, side, side], side * 0.2);
            let (cx, cy) = (x + ox, y + oy);
            let inside = (0..canvas).contains(&cx) && (0..canvas).contains(&cy);
            let hole = if inside { coverage[(cy * canvas + cx) as usize] } else { 0 };
            let alpha = if plain { hole } else { (body * (255 - hole) as f32).round() as u32 };
            out.push(alpha << 24 | rgb);
        }
    }
    Some(out)
}

/// 失败返回空句柄。调用者负责 DestroyIcon。
pub fn create(day: u32, size: i32, light_taskbar: bool, plain: bool) -> HICON {
    let Some(px) = pixels(day, size, light_taskbar, plain) else { return null_mut() };
    let Some(mut dib) = Dib::new(size, size) else { return null_mut() };
    dib.pixels().copy_from_slice(&px);
    let mask_bytes = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
    // SAFETY: CreateIconIndirect 会复制两张位图，之后可以删除原件。
    unsafe {
        let mask = CreateBitmap(size, size, 1, 1, mask_bytes.as_ptr().cast());
        let info =
            ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: dib.bitmap };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 每个日期、每种尺寸：数字完整落在方块里，四周留边，左右居中
    #[test]
    fn digits_fit_and_are_centered() {
        for size in [16, 20, 24, 28, 32, 40, 48] {
            for day in 1..=31 {
                let px = pixels(day, size, false, false).unwrap();
                let hole = |x: i32, y: i32| px[(y * size + x) as usize] >> 24 < 128;
                let mid = size / 4..size - size / 4;
                for i in mid.clone() {
                    let edges = [hole(0, i), hole(size - 1, i), hole(i, 0), hole(i, size - 1)];
                    assert_eq!(edges, [false; 4], "day {day} size {size} touches the border");
                }
                let cols: Vec<i32> =
                    (1..size - 1).filter(|&x| mid.clone().any(|y| hole(x, y))).collect();
                let (l, r) = (cols[0], size - 1 - cols[cols.len() - 1]);
                assert!((l - r).abs() <= 2, "day {day} size {size}: left {l} right {r}");
            }
        }
    }

    // 只有数字的样式：不被裁掉（四周笔迹比例与画布里一致），背景全透明
    #[test]
    fn plain_digits_are_not_cut_off() {
        for size in [16, 20, 24, 28, 32, 40, 48] {
            for day in 1..=31 {
                let px = pixels(day, size, false, true).unwrap();
                let ink = |x: i32, y: i32| px[(y * size + x) as usize] >> 24 > 64;
                let cols: Vec<i32> = (0..size).filter(|&x| (0..size).any(|y| ink(x, y))).collect();
                let (l, r) = (cols[0], size - 1 - cols[cols.len() - 1]);
                assert!((l - r).abs() <= 2, "day {day} size {size}: {l} {r}");
                assert!(l + r >= 0 && px[0] >> 24 == 0, "day {day} size {size}");
                // 最宽的数字也不能左右都贴边还被切：两侧至少有一侧留空
                assert!(l + r >= 1, "day {day} size {size}");
            }
        }
    }

    #[test]
    fn corners_are_transparent_and_color_follows_theme() {
        let dark = pixels(30, 32, false, false).unwrap();
        let light = pixels(30, 32, true, false).unwrap();
        assert!(dark[0] >> 24 < 40);
        assert_eq!(dark[16] & 0xFFFFFF, 0xFFFFFF);
        assert_eq!(light[16] & 0xFFFFFF, 0x1E3A8A);
    }

    // 人工检查用：cargo test -p qd-win dump_icons -- --ignored，写到 target\icons.bmp
    #[test]
    #[ignore]
    fn dump_icons() {
        const ROW: i32 = 56;
        let sizes = [16, 20, 24, 32, 48];
        let days = [1, 8, 11, 24, 30];
        let width = (sizes.iter().sum::<i32>() + 8 * sizes.len() as i32) * days.len() as i32;
        let mut img = vec![0u32; (width * ROW * 4) as usize];
        for (row, light) in [false, true, false, true].into_iter().enumerate() {
            let bg = if light { 0xEEEEEE } else { 0x101010 };
            let top = row as i32 * ROW;
            img[(top * width) as usize..((top + ROW) * width) as usize].fill(bg);
            let mut x0 = 4;
            for day in days {
                for size in sizes {
                    let px = pixels(day, size, light, row > 1).unwrap();
                    for (i, p) in px.iter().enumerate() {
                        let (x, y) = (i as i32 % size, i as i32 / size);
                        let d = &mut img[((top + 4 + y) * width + x0 + x) as usize];
                        *d = crate::raster::blend(*d, p & 0xFFFFFF, (p >> 24) as f32 / 255.0);
                    }
                    x0 += size + 8;
                }
            }
        }
        let mut f: Vec<u8> = b"BM".to_vec();
        let words = [(54 + img.len() * 4) as i32, 0, 54, 40, width, -ROW * 4, 1 | 32 << 16, 0];
        words.iter().for_each(|v| f.extend(v.to_le_bytes()));
        f.extend([0; 20]);
        img.iter().for_each(|p| f.extend(p.to_le_bytes()));
        std::fs::write("../../target/icons.bmp", f).unwrap();
    }
}
