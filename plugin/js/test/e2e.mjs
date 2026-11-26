#!/usr/bin/env node
/**
 * `@agent/plugin-sdk` 的端到端验证 —— 对着**真**的 agent 跑。
 *
 * 单测证明不了这个 SDK 有用：它的全部价值在于「和真服务端讲话讲得对不对」。
 * 所以这里起一个真的插件连接，走真的握手、真的注册、真的工具调用、真的状态注入。
 *
 * 前置：
 *   1. `pnpm build`（脚本用的是包的自身引用，解析到 `dist/`）
 *   2. agent 跑在 AGENT_PORT（默认 3100）
 *   3. 假 LLM 跑在 9099（`/tmp/e2e/fake_llm.py`）——只有「工具调用 + 状态注入」
 *      那一段需要它，因为那一段必须有模型参与
 *
 *   node test/e2e.mjs
 */

import { existsSync, readFileSync, unlinkSync, writeFileSync } from 'node:fs'
import { definePlugin } from '@agent/plugin-sdk'

const PORT = process.env.AGENT_PORT ?? '3100'
const BASE = `http://127.0.0.1:${PORT}`
const WS_URL = `ws://127.0.0.1:${PORT}/api/plugin-ws`
const E2E_DIR = '/tmp/e2e'
const REQUEST_LOG = `${E2E_DIR}/requests.jsonl`
const TOOL_MODE = `${E2E_DIR}/tool_mode`
const TOOL_NAME_FILE = `${E2E_DIR}/tool_name`

/** 插件的 id。刻意不用 `editor`，免得和别的测试互相顶掉实例。 */
const PLUGIN_ID = 'sdktest'
const TOOL_LOCAL = 'echo'
/** 工具的**线上名**：点换下划线（`sdktest.echo` → `sdktest_echo`） */
const TOOL_API_NAME = `${PLUGIN_ID}_${TOOL_LOCAL}`

const failures = []

function check(name, ok, detail = '') {
  console.log(`  ${ok ? '✅' : '❌'} ${name}${ok ? '' : `  ← ${detail}`}`)
  if (!ok) failures.push(name)
}

function readToken() {
  if (process.env.PLUGIN_REGISTER_TOKEN) return process.env.PLUGIN_REGISTER_TOKEN
  const env = readFileSync(new URL('../../../.env', import.meta.url), 'utf8')
  const line = env.split('\n').find((l) => l.startsWith('PLUGIN_REGISTER_TOKEN='))
  if (!line) throw new Error('未设置 PLUGIN_REGISTER_TOKEN，且 .env 里也没有')
  return line.split('=', 2)[1].trim()
}

async function get(path) {
  const res = await fetch(BASE + path)
  if (!res.ok) throw new Error(`GET ${path} → ${res.status}`)
  return res.json()
}

async function send(path, body, method = 'POST') {
  const res = await fetch(BASE + path, {
    method,
    headers: { 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw new Error(`${method} ${path} → ${res.status} ${await res.text()}`)
  return res.json()
}

async function waitFor(what, predicate, timeoutMs = 10_000) {
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    const value = await predicate()
    if (value) return value
    await sleep(50)
  }
  throw new Error(`等不到：${what}（超时 ${timeoutMs}ms）`)
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

/** 跑一次对话，返回收到的 SSE 事件名列表。 */
async function runChat(sessionId, roleId) {
  const url = `${BASE}/api/chat/stream?session_id=${sessionId}&message=go&thinking_enabled=false&role_id=${roleId}`
  const res = await fetch(url)
  const reader = res.body.getReader()
  const decoder = new TextDecoder()
  const events = []
  let buffer = ''

  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    buffer += decoder.decode(value, { stream: true })
    let cut
    while ((cut = buffer.indexOf('\n\n')) >= 0) {
      const chunk = buffer.slice(0, cut)
      buffer = buffer.slice(cut + 2)
      const line = chunk.split('\n').find((l) => l.startsWith('event: '))
      if (line) events.push(line.slice(7).trim())
    }
  }
  return events
}

/** 用裸 WebSocket 假装「另一个标签页」——用来验证被顶替后的换 id 重连。 */
function rawHello(instanceId, token) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(`${WS_URL}?token=${encodeURIComponent(token)}`)
    const timer = setTimeout(() => reject(new Error('裸连接握手超时')), 5000)
    ws.onopen = () =>
      ws.send(
        JSON.stringify({
          id: 'r-1',
          method: 'hello',
          params: {
            protocol_version: '2',
            plugin_id: PLUGIN_ID,
            instance_id: instanceId,
            label: '冒牌标签页',
            version: '0',
          },
        }),
      )
    ws.onmessage = (ev) => {
      const frame = JSON.parse(ev.data)
      if (frame.id !== 'r-1') return
      clearTimeout(timer)
      if (frame.result?.ok) resolve(ws)
      else reject(new Error(JSON.stringify(frame.error ?? frame.result)))
    }
    ws.onerror = () => {
      clearTimeout(timer)
      reject(new Error('裸连接出错'))
    }
  })
}

// ── 监听回调 ──────────────────────────────────────────────────────────────

const calls = { invoked: [], registered: [], errors: [] }

function makePlugin(token) {
  const plugin = definePlugin({
    id: PLUGIN_ID,
    label: 'SDK 测试',
    version: '0.1.0',
    tools: {
      [TOOL_LOCAL]: {
        chineseName: '回声',
        description: '原样返回传入的文本。',
        parameters: {
          type: 'object',
          properties: { text: { type: 'string' } },
          required: ['text'],
        },
        run({ text }, ctx) {
          calls.invoked.push({ text, ctx })
          return `SDK 收到: ${text}`
        },
      },
    },
    states: {
      counter: {
        chineseName: '计数器',
        description: '用于验证状态注入的一个数字。',
        schema: { type: 'integer' },
        get: () => 42,
      },
      absent: {
        chineseName: '永远没有的值',
        description: '用来验证「返回 undefined = 此刻没有值」。',
        schema: { type: 'string' },
        get: () => undefined,
      },
    },
  })

  plugin.on('registered', (r) => calls.registered.push(r))
  plugin.on('error', (e) => calls.errors.push(e.message))
  plugin.on('status', ({ status, reason }) => console.log(`  · [sdk] ${status}（${reason}）`))
  plugin.connect({ url: WS_URL, token })
  return plugin
}

// ── 主流程 ────────────────────────────────────────────────────────────────

async function main() {
  const token = readToken()

  try {
    await get('/api/health')
  } catch {
    throw new Error(`agent 没在 ${BASE} 上跑`)
  }

  // 干净起步：删掉上一轮留下的缓存记录，免得旧实例干扰断言
  await fetch(`${BASE}/api/plugins/${PLUGIN_ID}`, { method: 'DELETE' })

  console.log('1. 连接 + 握手 + 注册')
  const plugin = makePlugin(token)
  await waitFor('注册完成', () => calls.registered.length > 0)

  const reg = calls.registered[0]
  check('register 被接受', reg.ok === true, reg)
  check('工具已注册', reg.registered.includes(`${PLUGIN_ID}.${TOOL_LOCAL}`), reg.registered)
  check('状态已注册', reg.registered.includes(`${PLUGIN_ID}.counter`), reg.registered)
  check('没有被拒的条目', reg.rejected.length === 0, reg.rejected)
  check('SDK 认为已在线', plugin.online === true)

  const listed = (await get('/api/plugins')).plugins.find((p) => p.plugin_id === PLUGIN_ID)
  check('服务端看到插件在线', listed?.online === true, listed)
  check(
    '实例 id 用了 sessionStorage 里的那个',
    listed?.instances?.[0]?.instance_id === plugin.instance,
    { 服务端: listed?.instances, 本地: plugin.instance },
  )
  check('实例 id 形状合法', /^[a-zA-Z0-9_-]{1,64}$/.test(plugin.instance), plugin.instance)
  check('状态清单出现在服务端', listed?.states?.map((s) => s.key).sort().join() === 'absent,counter',
    listed?.states?.map((s) => s.key))

  console.log('2. 主动推状态（state.update 节流合并）')
  plugin.pushState({ counter: 41 })
  plugin.pushState({ counter: 42 })   // 同一次窗口内应当被合并掉，只发最后一个
  await sleep(400)
  const afterPush = (await get('/api/plugins')).plugins.find((p) => p.plugin_id === PLUGIN_ID)
  check('快照收到的是最后一次的值', afterPush?.instances?.[0]?.state_values?.counter === 42,
    afterPush?.instances?.[0]?.state_values)

  console.log('3. 真的跑一轮对话：工具调用 + 状态注入')
  const role = (await get('/api/roles'))[0]
  const originalTools = role.tools
  const session = await send('/api/sessions', {})

  writeFileSync(TOOL_NAME_FILE, TOOL_API_NAME)
  writeFileSync(TOOL_MODE, '')
  await send(`/api/roles/${role.id}`, {
    tools: [...originalTools, { name: `${PLUGIN_ID}.${TOOL_LOCAL}`, auto_run: true }],
  }, 'PUT')
  await send(`/api/sessions/${session.id}/state-selection`, {
    states: [`${PLUGIN_ID}.counter`, `${PLUGIN_ID}.absent`],
  }, 'PUT')

  const before = existsSync(REQUEST_LOG) ? readFileSync(REQUEST_LOG, 'utf8').split('\n').length : 0
  let events
  try {
    events = await runChat(session.id, role.id)
  } finally {
    unlinkSync(TOOL_MODE)
    unlinkSync(TOOL_NAME_FILE)
    await send(`/api/roles/${role.id}`, { tools: originalTools }, 'PUT')
  }

  check('出现 tool_call', events.includes('tool_call'), events)
  check('出现 tool_result', events.includes('tool_result'), events)
  check('对话正常结束', events.at(-1) === 'done', events)

  check('SDK 的 run() 真的被调到了', calls.invoked.length === 1, calls.invoked)
  if (calls.invoked.length > 0) {
    const { text, ctx } = calls.invoked[0]
    check('入参来自模型', text === '来自模型', text)
    check('ctx.sessionId 正确', ctx.sessionId === session.id, ctx)
    check('ctx.instanceId 正确', ctx.instanceId === plugin.instance, ctx)
    check('ctx.pluginId 正确', ctx.pluginId === PLUGIN_ID, ctx)
    check('ctx.toolUseId 非空', Boolean(ctx.toolUseId), ctx)
  }

  // 证据在**发出去的请求体**里：状态块是 system 的第二个 block
  const requests = readFileSync(REQUEST_LOG, 'utf8').trim().split('\n').slice(before)
  const first = JSON.parse(requests[0])
  const blocks = first.system ?? []
  const stateBlock = blocks.map((b) => b.text).find((t) => t?.includes('<环境状态>'))

  check('system 是块数组且有两块', blocks.length === 2, blocks.length)
  check('注入了状态块', Boolean(stateBlock))
  if (stateBlock) {
    console.log('  ── 注入的状态块 ──')
    for (const line of stateBlock.split('\n')) console.log(`  │ ${line}`)
    check('实时值被取到（走 SDK 的 get()）', stateBlock.includes('计数器（counter）: 42'), stateBlock)
    check('返回 undefined 的 key 标「不可用」', stateBlock.includes('永远没有的值（absent）: 不可用'), stateBlock)
  }

  console.log('4. 被同身份的连接顶替 → 换 instance_id 重连')
  const oldInstance = plugin.instance
  const impostor = await rawHello(oldInstance, token)
  try {
    await waitFor('SDK 用新 id 重新上线', () => plugin.online && plugin.instance !== oldInstance)
    check('换了新的 instance_id', plugin.instance !== oldInstance, {
      旧: oldInstance, 新: plugin.instance,
    })
    check('重新注册成功（工具不会消失）', calls.registered.length >= 2, calls.registered.length)

    const relisted = (await get('/api/plugins')).plugins.find((p) => p.plugin_id === PLUGIN_ID)
    const ids = relisted?.instances?.map((i) => i.instance_id) ?? []
    check('服务端同时看到两个实例', ids.length === 2, ids)
    check('新 id 在服务端列表里', ids.includes(plugin.instance), ids)
  } finally {
    impostor.close()
  }
  await waitFor('冒牌连接下线', async () => {
    const p = (await get('/api/plugins')).plugins.find((x) => x.plugin_id === PLUGIN_ID)
    return p?.instances?.length === 1
  })

  console.log('5. 令牌不对：要报错、不能假装在线')
  const bad = definePlugin({ id: `${PLUGIN_ID}bad`, tools: {}, states: {} })
  const badErrors = []
  bad.on('error', (e) => badErrors.push(e.message))
  bad.connect({ url: WS_URL, token: 'definitely-wrong', backoffBaseMs: 100, backoffMaxMs: 200 })
  await waitFor('收到错误', () => badErrors.length > 0, 8000)
  check('错误被暴露出来', badErrors.length > 0, badErrors)
  check('没有假装在线', bad.online === false)
  await bad.disconnect()

  console.log('6. 主动 disconnect 之后不再重连')
  await plugin.disconnect()
  await sleep(800)
  check('SDK 认为自己离线', plugin.online === false)
  const gone = (await get('/api/plugins')).plugins.find((p) => p.plugin_id === PLUGIN_ID)
  check('服务端看到它离线了', gone?.online === false, gone)
  check('断开过程没有报错', calls.errors.length === 0, calls.errors)

  await fetch(`${BASE}/api/plugins/${PLUGIN_ID}`, { method: 'DELETE' })

  console.log()
  if (failures.length > 0) {
    console.log(`❌ ${failures.length} 项失败: ${JSON.stringify(failures)}`)
    process.exit(1)
  }
  console.log('✅ 全部通过')
}

main().catch((e) => {
  console.error(`\n💥 ${e.message}`)
  process.exit(1)
})
