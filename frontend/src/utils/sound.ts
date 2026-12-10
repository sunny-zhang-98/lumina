/**
 * 界面提示音。
 *
 * 两个音：`done`（本轮回复结束）、`alert`（有工具等你审批）。
 * 音频文件在 `public/sounds/` 下，走绝对路径直接给 `Audio` —— 它们是运行时
 * 才拼出来的字符串，没法被 Vite 当成模块 import，所以不能放 `src/assets`。
 *
 * 三条约定：
 * - **单例复用**：同一个音效只建一个 `Audio`，`currentTime = 0` 重播。每次
 *   `new Audio()` 会重新请求一遍文件，连着响几下就开始卡。
 * - **失败静默**：浏览器没交互过会挡自动播放（`NotAllowedError`）。提示音不是
 *   功能，响不了就算了，不能让它抛异常把上层回调链打断。
 * - **可关**：开关存在 `localStorage`，默认开。
 */
import { ref } from 'vue'

export type SoundName = 'done' | 'alert'

const SOURCES: Record<SoundName, string> = {
  done: '/sounds/done.mp3',
  alert: '/sounds/alert.mp3',
}

/** 默认音量。文件本身已经压过响度，这里再收一点，免得在安静环境里突兀。 */
const VOLUME = 0.5

const STORAGE_KEY = 'lumina:sound'

const players = new Map<SoundName, HTMLAudioElement>()

/** 提示音总开关。读 localStorage；`localStorage` 不可用（隐私模式）时按开着算。 */
export const soundEnabled = ref(readEnabled())

function readEnabled(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) !== 'off'
  } catch {
    return true
  }
}

/** 改开关并落盘。 */
export function setSoundEnabled(on: boolean): void {
  soundEnabled.value = on
  try {
    localStorage.setItem(STORAGE_KEY, on ? 'on' : 'off')
  } catch {
    // 存不进去就只是刷新后失效，不影响本次会话内的开关
  }
}

function player(name: SoundName): HTMLAudioElement {
  let el = players.get(name)
  if (!el) {
    el = new Audio(SOURCES[name])
    el.preload = 'auto'
    el.volume = VOLUME
    players.set(name, el)
  }
  return el
}

/** 放一个提示音。同一音频上一遍没放完就直接从头来，不排队。 */
export function playSound(name: SoundName): void {
  console.log("play Sound", name);
  if (!soundEnabled.value) return
  if (muted.has(name)) return
  const el = player(name)
  el.currentTime = 0
  void el.play().catch((e) => {
    // 自动播放被挡 / 文件不存在 —— 静默吞掉
    console.warn(`playSound(${name}) failed, ignore`, el.src, el.currentSrc, el.duration, el.paused, e)
  })
}

/**
 * 掐掉正在响的某一个音（没在响就什么都不做）。
 *
 * 场景：`alert` 有 9 秒（长是为了人到得了），但用户就在跟前、直接点了批准 ——
 * 那 9 秒的铃声还在响就成了噪音。审批一旦落定，这个音就没有存在理由了。
 *
 * 只停这一个，别顺手全停：`done` 可能同时在响，那是另一件事的通知。
 */
export function stopSound(name: SoundName): void {
  const el = players.get(name)
  if (!el) return
  el.pause()
}

/**
 * 把某个音标成「暂停」，直到 `resumeSound` 解除。
 *
 * 为什么需要：光 `stopSound` 不够。`alert` 由 `tool_approval_required` 帧驱动，
 * 用户点完批准/拒绝之后，后端接着跑、很快又推下一帧 —— `playSound` 又把它放起来，
 * 听起来就像「刚才那一下没停」。所以停铃的同时**封一段**，等这一轮结束了再解。
 */
const muted = new Set<SoundName>()

export function muteSound(name: SoundName): void {
  muted.add(name)
  stopSound(name)
}

export function unmuteSound(name: SoundName): void {
  muted.delete(name)
}

/**
 * 页面加载时把两个文件预取一遍。
 *
 * 不预取的话，第一次响要等文件下载完，那个「延迟半秒」刚好把提示音拖到
 * 语境之外，听起来像是另一次操作发出的。
 */
export function preloadSounds(): void {
  for (const name of Object.keys(SOURCES) as SoundName[]) player(name)
}
