// 直接运行小程序的 utils/almanac.ts，导出 1900-12 到 2100-01 每一天的结果作为标准答案。
// 用法：node tools/gen-almanac/golden.cjs [miniprogram 目录]    约需几分钟，用满 CPU
// 输出：crates/qd-core/tests/golden/{days,countdown}.txt（哈希）、samples.txt（可读样本）
//       target/golden/{days,countdown}.txt（完整内容，逐行对比用，不进版本库）
const fs = require('fs')
const os = require('os')
const path = require('path')
const vm = require('vm')
const { stripTypeScriptTypes } = require('module')
const { Worker, isMainThread, workerData, parentPort } = require('worker_threads')

const root = path.resolve(__dirname, '../..')
const pad = (n) => String(n).padStart(2, '0')

// FNV-1a 32 位，Rust 那边用同一个算法
function fnv(text) {
  let h = 0x811c9dc5
  for (const b of Buffer.from(text, 'utf8')) h = Math.imul(h ^ b, 0x01000193) >>> 0
  return h.toString(16).padStart(8, '0')
}

if (isMainThread) {
  const mini = path.resolve(process.argv[2] || path.join(root, '../miniprogram-1/miniprogram'))
  const months = []
  for (let y = 1900; y <= 2100; y += 1) {
    for (let m = 1; m <= 12; m += 1) {
      const v = y * 100 + m
      if (v >= 190012 && v <= 210001) months.push([y, m])
    }
  }
  const results = new Array(months.length)
  let next = 0
  let done = 0
  const n = os.cpus().length
  const t0 = Date.now()
  for (let i = 0; i < n; i += 1) {
    const w = new Worker(__filename, { workerData: { mini } })
    const feed = () => {
      if (next < months.length) {
        w.postMessage({ i: next, month: months[next] })
        next += 1
      } else {
        w.postMessage(null)
      }
    }
    w.on('message', (msg) => {
      if (msg.i !== undefined) {
        results[msg.i] = msg
        done += 1
        if (done % 240 === 0) console.log(`${done}/${months.length} 月，${Math.round((Date.now() - t0) / 1000)} 秒`)
        if (done === months.length) finish(months, results)
      }
      feed()
    })
    w.on('error', (e) => { throw e })
  }
} else {
  const { mini } = workerData
  // 让 almanac.ts 里的 new Date() 变成可控的"今天"
  let fake = null
  const FakeDate = class extends Date {
    constructor(...a) {
      if (a.length === 0 && fake) super(...fake)
      else super(...a)
    }
  }
  const source = fs.readFileSync(path.join(mini, 'utils/almanac.ts'), 'utf8')
  const js = stripTypeScriptTypes(source).replace(/^export /gm, '')
  const load = vm.runInThisContext(
    `(function (require, Date) {${js}\nreturn { buildMonth, dayDetail, nextSolarTerm, upcomingHolidays } })`,
  )
  const { buildMonth, dayDetail, nextSolarTerm, upcomingHolidays } = load(
    (p) => require(path.resolve(mini, 'utils', p)), FakeDate,
  )
  parentPort.on('message', (job) => {
    if (!job) return process.exit(0)
    const [y, m] = job.month
    const dayLines = []
    const countLines = []
    for (const c of buildMonth(y, m).filter((x) => x.inMonth)) {
      fake = null
      const d = dayDetail(y, m, c.day)
      dayLines.push([
        d.ymd, c.lunarText, c.highlight ? 1 : 0, c.badge, d.lunarDate, d.ganzhi, d.zodiac, d.term,
        d.festivals.join(), d.yi.join(), d.ji.join(), d.chongSha,
        d.positions.map((p) => p.label + p.value).join(), d.hours.map((h) => h.zhi + h.range + h.luck).join(),
      ].join('|'))
      // 倒计时较慢：2000-2030 年逐日，其余年份每 5 天一次；只测 2099 年以内
      if (y >= 1901 && y <= 2099 && ((y >= 2000 && y <= 2030) || c.day % 5 === 1)) {
        fake = [y, m - 1, c.day, 12, 0, 0]
        const t = nextSolarTerm()
        const hs = upcomingHolidays().map((h) => [h.name, h.date, h.days].join()).join(';')
        countLines.push([`${y}-${pad(m)}-${pad(c.day)}`, [t.name, t.date, t.days].join(), hs].join('|'))
      }
    }
    parentPort.postMessage({ i: job.i, days: dayLines, count: countLines })
  })
  parentPort.postMessage({})
}

function finish(months, results) {
  const full = path.join(root, 'target/golden')
  const dir = path.join(root, 'crates/qd-core/tests/golden')
  fs.mkdirSync(full, { recursive: true })
  fs.mkdirSync(dir, { recursive: true })
  const tag = ([y, m]) => `${y}-${pad(m)}`
  const write = (f, lines) => fs.writeFileSync(f, lines.join('\n') + '\n')
  for (const [name, key] of [['days', 'days'], ['countdown', 'count']]) {
    write(path.join(full, `${name}.txt`), results.flatMap((r) => r[key]))
    write(path.join(dir, `${name}.txt`), results.flatMap((r, i) => (r[key].length ? [`${tag(months[i])} ${fnv(r[key].join('\n'))}`] : [])))
  }
  const all = results.flatMap((r) => r.days)
  write(path.join(dir, 'samples.txt'), all.filter((_, i) => i % 373 === 0))
  console.log(`完成：${all.length} 天，倒计时 ${results.reduce((n, r) => n + r.count.length, 0)} 天`)
  process.exit(0)
}
