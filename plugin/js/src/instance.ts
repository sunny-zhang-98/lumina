/**
 * `instance_id` 的生成与持久化。
 *
 * 「一个实例」在系统那边就等于「一条活着的 WebSocket」。同一个标签页刷新后应该
 * 接回**同一个**实例 —— 否则每次刷新都会在面板上多出一个新实例，而旧的那个要等
 * 服务端发现连接断了才消失。所以 id 必须存下来。
 *
 * # 为什么是 `sessionStorage` 而不是 `localStorage`
 *
 * `sessionStorage` 是 per-tab 的，`localStorage` 跨标签页共享。用后者的话，开两个
 * 标签页会读到同一个 id，于是后连上的把先连上的顶掉（关闭码 `4409`），两边反复互顶。
 *
 * # 复制标签页
 *
 * 复制标签页会把 `sessionStorage` 一并复制，于是两个标签页又同 id 了。
 * **这个没法在这里解决** —— 任何存在 `sessionStorage` 里的东西都会被一起复制，
 * 再加随机后缀也一样（后缀也在里面）。真正的解法在重连逻辑里：收到 `4409` 就换一个
 * 新 id 重连（见 `connection.ts`）。两个标签页各自分叉成独立实例，对编辑器来说
 * 正是想要的结果 —— 两个标签页本来就是两个编辑器。
 */

/** 生成出来的 id 形状：`tab-8f3a1c9d`。合法字符集见协议 `^[a-zA-Z0-9_-]{1,64}$`。 */
const PREFIX = 'tab-'

const STORAGE_KEY_PREFIX = 'lumina-plugin-instance:'

/**
 * `sessionStorage` 不可用时的退路（Node、部分隐私模式、被 CSP 限制的 iframe）。
 *
 * 退化成进程内存储：id 仍然稳定，只是刷新页面就换了 —— 那是能接受的最差情况，
 * 比抛异常好。
 */
const memory = new Map<string, string>()

export function storageKey(pluginId: string): string {
  return STORAGE_KEY_PREFIX + pluginId
}

function read(pluginId: string): string | undefined {
  try {
    const found = globalThis.sessionStorage?.getItem(storageKey(pluginId))
    if (found) return found
  } catch {
    // sessionStorage 存在但访问被拒（隐私模式等）—— 落到内存
  }
  return memory.get(pluginId)
}

function write(pluginId: string, instanceId: string): void {
  memory.set(pluginId, instanceId)
  try {
    globalThis.sessionStorage?.setItem(storageKey(pluginId), instanceId)
  } catch {
    // 同上：写不进去也不该让连接失败
  }
}

/** 本标签页在该插件上已有的 id；没有就生成一个并存下来。 */
export function getInstanceId(pluginId: string): string {
  const existing = read(pluginId)
  if (existing) return existing
  const fresh = newInstanceId()
  write(pluginId, fresh)
  return fresh
}

/**
 * 换一个新 id 并写回存储。
 *
 * 用在「被同身份的连接顶替」（`4409`）之后：说明有另一个标签页拿着同样的 id
 * 连进来了，继续用下去只会互顶，换一个就各走各的。
 */
export function rotateInstanceId(pluginId: string): string {
  const fresh = newInstanceId()
  write(pluginId, fresh)
  return fresh
}

/**
 * 造一个新 id。
 *
 * 优先 `crypto.getRandomValues` —— `Math.random` 在多个标签页同时启动时有撞的可能，
 * 而撞了的后果是互相顶掉，不是「随机性不够好」那么轻。
 */
export function newInstanceId(): string {
  const alphabet = 'abcdefghijklmnopqrstuvwxyz0123456789'
  const bytes = new Uint8Array(8)
  const cryptoObj = globalThis.crypto
  if (cryptoObj?.getRandomValues) {
    cryptoObj.getRandomValues(bytes)
  } else {
    for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256)
  }
  let out = ''
  for (const b of bytes) out += alphabet[b % alphabet.length]
  return PREFIX + out
}
