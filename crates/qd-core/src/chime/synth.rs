//! 音效合成：运行时算出来，不带音频素材，没有版权问题，也不占安装包体积。

use std::f32::consts::TAU;

pub const RATE: u32 = 22_050;
/// 开头留一点静音：蓝牙音箱、省电的声卡刚唤醒时会吃掉开头
const LEAD: f32 = 0.15;
const PEAK: f32 = 0.9;

fn samples(secs: f32) -> usize {
    (secs * RATE as f32) as usize
}

/// 把一个音混进 out，从 at 秒开始
fn mix(out: &mut Vec<f32>, at: f32, tone: &[f32]) {
    let start = samples(at);
    if out.len() < start + tone.len() {
        out.resize(start + tone.len(), 0.0);
    }
    out[start..].iter_mut().zip(tone).for_each(|(o, t)| *o += t);
}

/// 结尾 20 毫秒渐隐，避免"啪"的一声
fn fade_out(tone: &mut [f32]) {
    let n = samples(0.02).min(tone.len());
    let len = tone.len();
    for (i, v) in tone[len - n..].iter_mut().enumerate() {
        *v *= 1.0 - (i + 1) as f32 / n as f32;
    }
}

/// 钟：若干不成整数倍的分音各自衰减，音越高衰减越快
fn bell(freq: f32, secs: f32) -> Vec<f32> {
    const PARTIALS: [(f32, f32, f32); 6] = [
        // 频率倍数、强度、衰减速度
        (0.5, 0.22, 1.2),
        (1.0, 1.0, 1.9),
        (1.19, 0.22, 2.8),
        (2.0, 0.45, 3.6),
        (2.76, 0.22, 5.5),
        (4.07, 0.10, 9.0),
    ];
    let mut tone: Vec<f32> = (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.004).min(1.0);
            let sum: f32 = PARTIALS
                .iter()
                .map(|(k, a, decay)| a * (-decay * t).exp() * (TAU * freq * k * t).sin())
                .sum();
            attack * sum
        })
        .collect();
    fade_out(&mut tone);
    tone
}

/// 布谷鸟的一个音：接近正弦，带一点二次谐波，起音柔和，音高略微下滑
fn whistle(freq: f32, secs: f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    let mut tone: Vec<f32> = (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE as f32;
            phase = (phase + freq * (1.0 - 0.03 * t / secs) / RATE as f32).fract();
            let attack = (t / 0.03).min(1.0);
            let release = ((secs - t) / 0.08).clamp(0.0, 1.0);
            let wave = (TAU * phase).sin() + 0.18 * (TAU * phase * 2.0).sin();
            attack * release * wave
        })
        .collect();
    fade_out(&mut tone);
    tone
}

/// 整点叮咚，半点一声叮
/// 钟声+语音：最后一下敲响后再过一会儿开口，余音垫在语音下面，不必干等它散尽
pub fn voice_after_bell(half: bool) -> f32 {
    LEAD + if half { 0.0 } else { 0.7 } + 0.9
}

pub fn bell_chime(half: bool) -> Vec<f32> {
    let mut out = Vec::new();
    mix(&mut out, LEAD, &bell(659.26, 2.2));
    if !half {
        mix(&mut out, LEAD + 0.7, &bell(523.25, 2.6));
    }
    out
}

/// 十二小时制，零点、正午叫十二声
pub fn cuckoo_calls(hour: u32, half: bool) -> u32 {
    if half {
        1
    } else {
        (hour + 11) % 12 + 1
    }
}

/// 每叫一声的间隔（秒）
const CALL: f32 = 0.95;

pub fn cuckoo_chime(calls: u32) -> Vec<f32> {
    let mut out = Vec::new();
    for i in 0..calls {
        let at = LEAD + i as f32 * CALL;
        mix(&mut out, at, &whistle(667.0, 0.20));
        mix(&mut out, at + 0.27, &whistle(540.0, 0.32));
    }
    out
}

/// 音量 1–100 换算成振幅。人耳对响度的感觉接近平方关系
pub fn gain(volume: u32) -> f32 {
    (volume.min(100) as f32 / 100.0).powi(2)
}

/// 打包成单声道 16 位 WAV
pub fn wav(tone: &[f32], volume: u32) -> Vec<u8> {
    let peak = tone.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let scale = PEAK / peak * gain(volume) * f32::from(i16::MAX);
    let bytes = tone.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // PCM
    out.extend(1u16.to_le_bytes()); // 单声道
    out.extend(RATE.to_le_bytes());
    out.extend((RATE * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    tone.iter().for_each(|v| out.extend(((v * scale) as i16).to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 某个频率的强度（Goertzel）
    fn power(tone: &[f32], freq: f32) -> f32 {
        let k = 2.0 * (TAU * freq / RATE as f32).cos();
        let (mut a, mut b) = (0.0f32, 0.0f32);
        for v in tone {
            (a, b) = (v + k * a - b, a);
        }
        (a * a + b * b - k * a * b) / (tone.len() as f32).powi(2)
    }

    fn all() -> Vec<Vec<f32>> {
        let cuckoos = (1..=12).map(cuckoo_chime);
        cuckoos.chain([bell_chime(false), bell_chime(true)]).collect()
    }

    #[test]
    fn starts_and_ends_silent_without_clicks() {
        for tone in all() {
            assert!(tone[..samples(LEAD)].iter().all(|v| *v == 0.0));
            assert!(tone.last().unwrap().abs() < 1e-3);
            let peak = tone.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            // 相邻两个采样跳得太猛就是爆音
            let jump = tone.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            assert!(jump / peak < 0.75, "{}", jump / peak);
        }
    }

    #[test]
    fn pitches_are_right() {
        let call = cuckoo_chime(1);
        let first = &call[samples(LEAD)..samples(LEAD + 0.2)];
        let second = &call[samples(LEAD + 0.27)..samples(LEAD + 0.59)];
        assert!(power(first, 660.0) > 10.0 * power(first, 540.0));
        assert!(power(second, 532.0) > 10.0 * power(second, 660.0));
        let ding = bell_chime(true);
        assert!(power(&ding, 659.26) > 20.0 * power(&ding, 523.25));
        let dong = &bell_chime(false)[samples(LEAD + 1.8)..];
        assert!(power(dong, 523.25) > 2.0 * power(dong, 659.26));
    }

    #[test]
    fn cuckoo_counts_the_hour() {
        let counts: Vec<u32> = (0..24).map(|h| cuckoo_calls(h, false)).collect();
        let want = [12, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        assert_eq!(counts[..12], want);
        assert_eq!(counts[12..], want);
        assert_eq!(cuckoo_calls(15, true), 1);
        // 数一数真的有几声：按 10 毫秒一段看有没有声音，每声两个音
        for n in 1..=12 {
            let tone = cuckoo_chime(n);
            let loud: Vec<bool> =
                tone.chunks(samples(0.01)).map(|c| c.iter().any(|v| v.abs() > 0.1)).collect();
            let onsets = loud.windows(2).filter(|w| !w[0] && w[1]).count();
            assert_eq!(onsets as u32, n * 2);
        }
    }

    #[test]
    fn wav_is_well_formed_and_never_clips() {
        for tone in all() {
            for volume in [1, 50, 100, 999] {
                let w = wav(&tone, volume);
                assert_eq!(w.len(), 44 + tone.len() * 2);
                assert_eq!(u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize, w.len() - 8);
                let max = w[44..]
                    .chunks(2)
                    .map(|b| i32::from(i16::from_le_bytes([b[0], b[1]])).abs())
                    .max();
                let want = PEAK * gain(volume) * 32767.0;
                assert!((max.unwrap() as f32 - want).abs() <= 2.0);
            }
        }
        // 静音、空数据也不能出错
        assert_eq!(wav(&[], 50).len(), 44);
        assert!(wav(&[0.0; 4], 50)[44..].iter().all(|b| *b == 0));
    }

    #[test]
    fn longest_chime_is_short_enough() {
        assert!(cuckoo_chime(12).len() < samples(12.0));
    }
}
