// 用香港天文台的公历农历对照表核对农历日期和节气（独立于小程序的权威来源）。
// 用法：node tools/gen-almanac/check-hko.cjs <存放 T1901c.txt…T2100c.txt 的目录>
// 先跑 golden.cjs 生成 target/golden/days.txt。
// 表格来自 https://www.hko.gov.hk/tc/gts/time/calendar/text/files/T{年}c.txt
const fs = require('fs')
const path = require('path')

const dir = process.argv[2]
const MONTHS = ['正', '二', '三', '四', '五', '六', '七', '八', '九', '十', '十一', '十二']
const NAME = { 冬: '十一', 腊: '十二' }
// 天文台用繁体
const SIMPLE = { 驚: '惊', 蟄: '蛰', 穀: '谷', 滿: '满', 種: '种', 處: '处' }
const simple = (s) => s.replace(/./g, (c) => SIMPLE[c] || c)

const ours = new Map(
  fs.readFileSync(path.resolve(__dirname, '../../target/golden/days.txt'), 'utf8').trim().split('\n').map((l) => {
    const f = l.split('|')
    const [, leap, month, day] = /^农历(闰?)(.)月(..)$/.exec(f[4])
    return [f[0], { leap: !!leap, month: NAME[month] || month, day, term: f[7].startsWith('今日') ? f[7].slice(2) : '' }]
  }),
)

const pad = (n) => String(n).padStart(2, '0')
const diffs = []
let checked = 0
let monthStarts = 0
let terms = 0
for (let y = 1901; y <= 2100; y += 1) {
  const text = new TextDecoder('utf-8').decode(fs.readFileSync(path.join(dir, `T${y}c.txt`)))
  let rows = 0
  for (const line of text.split(/\r?\n/)) {
    const m = /^(\d{4})年(\d{1,2})月(\d{1,2})日\s+(\S+)\s+星期\S(?:\s+(\S+))?\s*$/.exec(line.replace(/　/g, ' '))
    if (!m) continue
    rows += 1
    const ymd = `${m[1]}-${pad(m[2])}-${pad(m[3])}`
    const our = ours.get(ymd)
    if (!our) continue
    checked += 1
    const month = /^[閏閠]?(.+)月$/.exec(m[4])
    if (month) {
      monthStarts += 1
      const want = { leap: /^[閏閠]/.test(m[4]), month: month[1] }
      if (!MONTHS.includes(want.month)) throw new Error(`${ymd} 看不懂的月份 ${m[4]}`)
      if (our.day !== '初一' || our.leap !== want.leap || our.month !== want.month) {
        diffs.push(`${ymd} 农历：天文台 ${m[4]}初一，我们 ${our.leap ? '闰' : ''}${our.month}月${our.day}`)
      }
    } else if (m[4] !== our.day) {
      diffs.push(`${ymd} 农历：天文台 ${m[4]}，我们 ${our.day}`)
    }
    const term = simple(m[5] || '')
    if (term) terms += 1
    if (term !== our.term) diffs.push(`${ymd} 节气：天文台「${term}」，我们「${our.term}」`)
  }
  if (rows < 365) throw new Error(`${y} 年只解析出 ${rows} 天`)
}
console.log(`核对 ${checked} 天，其中月首 ${monthStarts} 个、节气 ${terms} 个；不同 ${diffs.length} 处`)
diffs.forEach((d) => console.log(d))
