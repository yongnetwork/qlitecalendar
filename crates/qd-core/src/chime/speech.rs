//! 语音报时说的话。

const NUMBERS: [&str; 13] =
    ["零", "一", "两", "三", "四", "五", "六", "七", "八", "九", "十", "十一", "十二"];

/// 现在是下午三点整 / 现在是晚上八点半
pub fn phrase(hour: u32, minute: u32) -> String {
    let hour = hour % 24;
    let period = match hour {
        0..=4 => "凌晨",
        5..=7 => "早上",
        8..=11 => "上午",
        12 => "中午",
        13..=17 => "下午",
        _ => "晚上",
    };
    // 零点说"零点"，中午说"十二点"
    let spoken = if hour > 12 { hour - 12 } else { hour };
    let tail = if minute >= 30 { "半" } else { "整" };
    format!("现在是{period}{}点{tail}", NUMBERS[spoken as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases() {
        for (h, m, want) in [
            (0, 0, "现在是凌晨零点整"),
            (2, 0, "现在是凌晨两点整"),
            (6, 30, "现在是早上六点半"),
            (9, 0, "现在是上午九点整"),
            (12, 0, "现在是中午十二点整"),
            (12, 30, "现在是中午十二点半"),
            (15, 0, "现在是下午三点整"),
            (18, 0, "现在是晚上六点整"),
            (22, 0, "现在是晚上十点整"),
            (23, 30, "现在是晚上十一点半"),
        ] {
            assert_eq!(phrase(h, m), want);
        }
    }

    #[test]
    fn every_slot_has_its_own_phrase() {
        let mut all: Vec<String> = (0..48).map(|i| phrase(i / 2, i % 2 * 30)).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 48);
    }
}
