// 从小程序的 libs/lunar.js 生成 crates/qd-core/src/calendar/data.rs。
// 用法：node tools/gen-almanac/gen.cjs [miniprogram 目录]
// 什么时候要重跑：小程序的 lunar.js 更新后（每年 11 月补下一年的放假安排）。
const fs = require('fs')
const path = require('path')
const assert = require('assert')

const root = path.resolve(__dirname, '../..')
const mini = path.resolve(process.argv[2] || path.join(root, '../miniprogram-1/miniprogram'))
const { Solar, Lunar, LunarYear, LunarUtil: U, HolidayUtil } = require(path.join(mini, 'libs/lunar.js'))

const DAY = 864e5
const days = (ymd) => {
  const [y, m, d] = ymd.split('-').map(Number)
  return Math.round(Date.UTC(y, m - 1, d) / DAY)
}
const rows = (items, per = 12) => {
  const out = []
  for (let i = 0; i < items.length; i += per) out.push('    ' + items.slice(i, i + per).join(', ') + ',')
  return out.join('\n')
}

// ---- 农历年：每月大小 + 闰月 ----
const FIRST_YEAR = 1900
const LAST_YEAR = 2100
const lunarYears = []
let cursor = days(Lunar.fromYmd(FIRST_YEAR, 1, 1).getSolar().toYmd())
const firstDay = cursor
for (let y = FIRST_YEAR; y <= LAST_YEAR; y += 1) {
  assert.strictEqual(days(Lunar.fromYmd(y, 1, 1).getSolar().toYmd()), cursor, `农历 ${y} 年不连续`)
  const months = LunarYear.fromYear(y).getMonthsInYear()
  let bits = 0
  let leap = 0
  months.forEach((m, i) => {
    assert([29, 30].includes(m.getDayCount()))
    if (m.getDayCount() === 30) bits |= 1 << i
    if (m.getMonth() < 0) leap = -m.getMonth()
    cursor += m.getDayCount()
  })
  assert.strictEqual(months.length, leap ? 13 : 12)
  lunarYears.push('0x' + (bits | (leap << 16)).toString(16).padStart(5, '0'))
}

// ---- 节气：每个节气在当月的几号 = 最早日 + 2 位偏移 ----
const TERMS = ['小寒', '大寒', '立春', '雨水', '惊蛰', '春分', '清明', '谷雨', '立夏', '小满', '芒种', '夏至',
  '小暑', '大暑', '立秋', '处暑', '白露', '秋分', '寒露', '霜降', '立冬', '小雪', '大雪', '冬至']
const TERM_LAST_YEAR = LAST_YEAR + 1
const termDays = []
for (let y = FIRST_YEAR; y <= TERM_LAST_YEAR; y += 1) {
  const table = Solar.fromYmd(y, 6, 15).getLunar().getJieQiTable()
  termDays.push(TERMS.map((name, k) => {
    // 表从上一年冬至排起，当年的冬至另有键名
    const s = table[name === '冬至' ? 'DONG_ZHI' : name]
    assert.strictEqual(s.getYear(), y, `${y} ${name}`)
    assert.strictEqual(s.getMonth(), (k >> 1) + 1, `${y} ${name}`)
    return s.getDay()
  }))
}
const termBase = TERMS.map((_, k) => Math.min(...termDays.map((t) => t[k])))
const termBits = termDays.map((t) => {
  let v = 0n
  t.forEach((d, k) => {
    const off = d - termBase[k]
    assert(off >= 0 && off < 4)
    v |= BigInt(off) << BigInt(k * 2)
  })
  return '0x' + v.toString(16).padStart(12, '0')
})

// ---- 宜忌：月支 × 日干支 ----
const words = []
const wordId = (w) => {
  if (!words.includes(w)) words.push(w)
  return words.indexOf(w)
}
const bytes = []
const seen = new Map()
const index = []
for (let zhi = 0; zhi < 12; zhi += 1) {
  for (let d = 0; d < 60; d += 1) {
    const lists = [U.getDayYi, U.getDayJi].map((f) => {
      const all = [0, 12, 24, 36, 48].map((m) => f.call(U, U.JIA_ZI[zhi + m], U.JIA_ZI[d]))
      all.forEach((l) => assert.deepStrictEqual(l, all[0]))
      return all[0]
    })
    const key = JSON.stringify(lists)
    if (!seen.has(key)) {
      seen.set(key, bytes.length)
      lists.forEach((l) => bytes.push(l.length, ...l.map(wordId)))
    }
    index.push(seen.get(key))
  }
}
assert(words.length < 256 && bytes.length < 65536)

// ---- 按日干、日支查的小表：遍历 60 甲子实际取值 ----
const sha = []
const positions = [[], [], []]
const hourLuck = []
const start = Solar.fromYmd(2000, 1, 7) // 甲子日
assert.strictEqual(start.getLunar().getDayInGanZhi(), '甲子')
for (let i = 0; i < 60; i += 1) {
  const l = start.next(i).getLunar()
  const put = (list, at, v) => {
    if (list[at] === undefined) list[at] = v
    assert.strictEqual(list[at], v)
  }
  put(sha, i % 12, l.getDaySha())
  put(positions[0], i % 10, l.getDayPositionCaiDesc())
  put(positions[1], i % 10, l.getDayPositionXiDesc())
  put(positions[2], i % 10, l.getDayPositionFuDesc())
  const mask = l.getTimes().slice(0, 12).reduce((m, t, k) => {
    assert.strictEqual(t.getZhi(), U.ZHI[k + 1])
    assert(['吉', '凶'].includes(t.getTianShenLuck()))
    return m | (t.getTianShenLuck() === '吉' ? 1 << k : 0)
  }, 0)
  put(hourLuck, i % 12, mask)
  const chong = U.SHENGXIAO[((i % 12) + 6) % 12 + 1]
  assert.strictEqual(l.getDayChongShengXiao(), chong)
}

// ---- 放假、调休 ----
const epoch = days('2000-01-01')
const names = []
const holidays = []
let lastPlanned = 0
for (let y = 2000; y <= 2100; y += 1) {
  HolidayUtil.getHolidays(y).forEach((h) => {
    const d = days(h.getDay())
    const off = days(h.getTarget()) - d
    assert(Math.abs(off) < 128)
    if (!names.includes(h.getName())) names.push(h.getName())
    holidays.push([d - epoch, names.indexOf(h.getName()), h.isWork() ? 1 : 0, off])
    lastPlanned = Math.max(lastPlanned, Number(h.getTarget().slice(0, 4)))
  })
}
holidays.sort((a, b) => a[0] - b[0])
holidays.forEach((h, i) => assert(i === 0 || h[0] > holidays[i - 1][0], '同一天有两条放假记录'))

const str = (s) => JSON.stringify(s)
const out = `// 由 tools/gen-almanac/gen.cjs 从小程序的 libs/lunar.js 生成，不要手改。
// 放假安排截止 ${lastPlanned} 年，共 ${holidays.length} 条。

pub const FIRST_YEAR: i32 = ${FIRST_YEAR};
/// 农历 ${FIRST_YEAR} 年正月初一，距 1970-01-01 的天数
pub const FIRST_DAY: i32 = ${firstDay};

/// 每个农历年：第 i 位为 1 表示第 i 个月（含闰月）是大月，第 16 位起是闰月月份，0 表示没有
pub static LUNAR_YEARS: [u32; ${lunarYears.length}] = [
${rows(lunarYears)}
];

/// 各节气在当月的最早日期，从小寒开始
pub static TERM_BASE: [u8; 24] = [
${rows(termBase.map(String), 24)}
];

/// 每个公历年：第 k 个节气比最早日期晚几天，各占 2 位
pub static TERM_OFFSETS: [u64; ${termBits.length}] = [
${rows(termBits, 8)}
];

/// 宜忌用词，空格分隔
pub static YI_JI_WORDS: &str = ${str(words.join(' '))};

/// [月支 * 60 + 日干支] -> YI_JI 里的起始位置
pub static YI_JI_INDEX: [u16; 720] = [
${rows(index.map(String), 20)}
];

/// 宜的个数、各词编号，忌的个数、各词编号
pub static YI_JI: [u8; ${bytes.length}] = [
${rows(bytes.map(String), 40)}
];

/// 按日支：煞方
pub static SHA: [&str; 12] = [${sha.map(str).join(', ')}];

/// 按日干：财神、喜神、福神方位
pub static POSITIONS: [[&str; 10]; 3] = [
${positions.map((p) => '    [' + p.map(str).join(', ') + '],').join('\n')}
];

/// 按日支：第 k 位为 1 表示第 k 个时辰（子时起）吉
pub static HOUR_LUCK: [u16; 12] = [${hourLuck.join(', ')}];

pub static HOLIDAY_NAMES: [&str; ${names.length}] = [${names.map(str).join(', ')}];

/// (距 2000-01-01 的天数, 名称编号 | 调休上班 << 7, 到节日当天的天数)
pub static HOLIDAYS: [(u16, u8, i8); ${holidays.length}] = [
${rows(holidays.map(([d, n, w, o]) => `(${d}, ${n | (w << 7)}, ${o})`), 10)}
];
`
const file = path.join(root, 'crates/qd-core/src/calendar/data.rs')
fs.mkdirSync(path.dirname(file), { recursive: true })
fs.writeFileSync(file, out)
console.log(`data.rs: 农历 ${lunarYears.length} 年, 节气 ${termBits.length} 年, 宜忌 ${seen.size} 组 ${bytes.length} 字节, 放假 ${holidays.length} 条（截止 ${lastPlanned}）`)
