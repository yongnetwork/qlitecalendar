// 生成 crates/qd-core/src/cities_data.rs：天气用的省市名单和坐标。
// 用法：node tools/gen-cities/gen.cjs <目录>
//   目录里放 cities500.txt（https://download.geonames.org/export/dump/cities500.zip 解压）
//   和 infos.json（https://geo.datav.aliyun.com/areas_v3/bound/infos.json，只用来核对，不进成品）
// 坐标全部来自 GeoNames（CC BY 4.0，软件里注明了来源）；省市名单来自小程序的 packageRegion/china-codes.ts。
const fs = require('fs')
const path = require('path')
const { stripTypeScriptTypes } = require('module')

const dir = process.argv[2]
const root = path.resolve(__dirname, '../..')
const codes = path.join(root, '../miniprogram-1/miniprogram/packageRegion/china-codes.ts')
const CHINA = new Function(stripTypeScriptTypes(fs.readFileSync(codes, 'utf8')).replace('export const', 'const') + ';return CHINA')()
const places = fs.readFileSync(path.join(dir, 'cities500.txt'), 'utf8').split('\n').map((l) => l.split('\t'))
  .filter((r) => ['CN', 'HK', 'MO'].includes(r[8]))
  .map((r) => ({ names: new Set(r[3].split(',').concat(r[1])), lat: +r[4], lng: +r[5], seat: /^PPL(A|C)/.test(r[7]), pop: +r[14] }))
const infos = Object.values(JSON.parse(fs.readFileSync(path.join(dir, 'infos.json'), 'utf8')))

const km = (p, [lng, lat]) => {
  const r = Math.PI / 180
  return Math.hypot((lng - p.lng) * r * Math.cos(((p.lat + lat) / 2) * r), (lat - p.lat) * r) * 6371
}
const PROVINCE = /(特别行政区|壮族自治区|回族自治区|维吾尔自治区|自治区|省|市)$/
const PEOPLES = /(蒙古族藏族|土家族苗族|藏族羌族|布依族苗族|苗族侗族|哈尼族彝族|壮族苗族|傣族景颇族|黎族苗族|蒙古|柯尔克孜|哈萨克|朝鲜族|藏族|彝族|回族|白族|傣族|傈僳族|苗族|侗族|黎族)+$/
const short = (n) => n.replace(/(特别行政区|自治州|自治县|地区|林区|盟|市|县)$/, '').replace(PEOPLES, '')

// 自治州、盟没有同名的地点，明确指定驻地
const SEATS = {
  兴安盟: '乌兰浩特', 锡林郭勒盟: '锡林浩特', 阿拉善盟: '巴彦浩特', 延边朝鲜族自治州: '延吉', 湘西土家族苗族自治州: '吉首',
  阿坝藏族羌族自治州: '马尔康', 甘孜藏族自治州: '康定', 凉山彝族自治州: '西昌', 黔西南布依族苗族自治州: '兴义', 黔东南苗族侗族自治州: '凯里',
  黔南布依族苗族自治州: '都匀', 红河哈尼族彝族自治州: '蒙自', 西双版纳傣族自治州: '景洪', 德宏傣族景颇族自治州: '芒市', 怒江傈僳族自治州: '六库',
  迪庆藏族自治州: '香格里拉', 临夏回族自治州: '临夏', 甘南藏族自治州: '合作', 海北藏族自治州: '西海', 黄南藏族自治州: '隆务',
  海南藏族自治州: '恰卜恰', 果洛藏族自治州: '大武', 玉树藏族自治州: '结古', 海西蒙古族藏族自治州: '德令哈', 博尔塔拉蒙古自治州: '博乐',
  巴音郭楞蒙古自治州: '库尔勒',
}

const index = new Map()
for (const p of places) for (const n of p.names) index.set(n, [...(index.get(n) || []), p])

const out = []
const report = { named: 0, seat: 0, dropped: [], maxKm: 0, check: [] }
// 高德查不到港澳区级的天气，先不放
for (const [province, cities] of CHINA.filter((p) => !/特别行政区/.test(p[0]))) {
  // 重庆在名单里拆成"城区、郊县"，合成一个
  const list = province === '重庆市' ? ['重庆市'] : cities.map((c) => c[0])
  const row = []
  for (const name of list) {
    const ref = infos.find((i) => i.name === name && i.level !== 'district') || infos.find((i) => i.name === name) ||
      (list.length === 1 ? infos.find((i) => i.name === province) : null)
    // 双河、昆玉没有合适的地点，线上核对时落到了邻县
    if (!ref || !ref.center || ['双河市', '昆玉市'].includes(name)) {
      report.dropped.push(name)
      continue
    }
    const near = (p) => km(p, ref.center)
    const s = SEATS[name]
    const wanted = s ? [s, `${s}市`, `${s}镇`, `${s}街道`, `${s}县`] : [name, short(name)]
    const named = wanted.flatMap((n) => index.get(n) || []).filter((p) => near(p) < 80).sort((a, b) => b.pop - a.pop)
    // 自治州等没有同名地点：取附近的行政驻地，没有就取人口最多的
    const around = places.filter((p) => near(p) < 30).sort((a, b) => b.seat - a.seat || b.pop - a.pop)
    const p = named[0] || around[0]
    if (!p) {
      report.dropped.push(name)
      continue
    }
    report[named[0] ? 'named' : 'seat'] += 1
    if (!named[0] || s) report.check.push([province, name, (p.lat).toFixed(2), (p.lng).toFixed(2), named[0] ? 'named seat' : 'nearest'])
    report.maxKm = Math.max(report.maxKm, near(p))
    row.push([short(name), Math.round(p.lat * 100), Math.round(p.lng * 100)])
  }
  const dup = row.map((r) => r[0]).filter((n, i, a) => a.indexOf(n) !== i)
  if (dup.length) throw new Error(`${province} 重名：${dup}`)
  if (row.length) out.push([province.replace(PROVINCE, ''), row])
}

const body = out.map(([p, row]) => `    (${JSON.stringify(p)}, &[\n        ${row.map(([n, a, b]) => `(${JSON.stringify(n)}, ${a}, ${b})`).join(', ')},\n    ]),`).join('\n')
fs.writeFileSync(path.join(root, 'crates/qd-core/src/cities_data.rs'), `// 由 tools/gen-cities/gen.cjs 生成，不要手改。坐标来自 GeoNames（CC BY 4.0）。

/// (省, [(市, 纬度 × 100, 经度 × 100)])
#[rustfmt::skip]
#[allow(clippy::type_complexity)]
pub static CITIES: &[(&str, &[(&str, i16, i16)])] = &[
${body}
];
`)
console.log(`${out.length} 个省级，${out.reduce((n, p) => n + p[1].length, 0)} 个城市；同名 ${report.named}，取驻地 ${report.seat}，离参考位置最远 ${report.maxKm.toFixed(0)} 公里；放弃：${report.dropped.join(' ') || '无'}`)
fs.writeFileSync(path.join(dir, 'check.json'), JSON.stringify(report.check)) // 没有同名地点的，拿去线上逐个核对
console.log('名字最长：', out.flatMap((p) => p[1].map((c) => c[0])).sort((a, b) => b.length - a.length).slice(0, 6).join(' '), '；一省最多', Math.max(...out.map((p) => p[1].length)))
