// 本地跑真正的后端路由（miniprogram-1/server/src/routes/desktop.ts），不连数据库、不碰线上。
// 用法：node tools/local-api/server.mjs [端口]
// 用 Node 自带的类型剥离直接运行 TypeScript，不生成 dist。
import { createRequire } from 'node:module'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

const server = path.resolve(import.meta.dirname, '../../../miniprogram-1/server')
const require = createRequire(path.join(server, 'package.json'))
const load = (f) => import(pathToFileURL(f).href)
const { default: Fastify } = await load(require.resolve('fastify'))
const { default: rateLimit } = await load(require.resolve('@fastify/rate-limit'))
const { default: desktopRoutes } = await load(path.join(server, 'src/routes/desktop.ts'))

const app = Fastify({ logger: false })
await app.register(rateLimit, { max: 120, timeWindow: '1 minute' })
app.addHook('onResponse', async (req, reply) => console.log(`${req.method} ${req.url} ${reply.statusCode} ua=${req.headers['user-agent']}`))
await app.register(desktopRoutes)
// 假天气：不连高德。几个特殊坐标用来测坏数据
app.get('/api/weather', (q, r) => {
  const ok = (city) => ({ city, district: '', weather: '小雨', temp: 16, low: 10, high: 23, humidity: 63, wind: '东南风 ≤3级' })
  switch (q.query.lat) {
    case undefined: return r.send(ok('苏州市'))
    case '22.28': return r.send({ ...ok('香港特别行政区'), weather: '', temp: 0 })
    case '30.00': return r.type('application/json').send('{"city":')
    case '31.00': return r.code(502).send({ message: '天气获取失败' })
    case '32.00': return r.redirect('/api/weather')
    case '33.00': return r.send('x'.repeat(3_000_000))
    case '34.00': return undefined // 不回应
    default: return r.send(ok('南京市'))
  }
})
await app.listen({ port: Number(process.argv[2] || 0), host: '127.0.0.1' })
console.log(`listening ${app.server.address().port}`)
