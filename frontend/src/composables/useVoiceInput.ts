// 语音输入的状态机：空闲 → 录音 → 转写 → 空闲。
//
// 只管**录音和上传**，不管录出来的文字往哪儿塞 —— 那是调用方的事
// （ChatView 把它写进 `inputText`）。和 `useInstructionMode` 同一个分工：
// composable 持状态和副作用，视图只做接线。
//
// 刻意不引第三方录音库：`getUserMedia` + `MediaRecorder` 是浏览器原生能力，
// 引一个库只会多一层要跟着升级的依赖。

import { onScopeDispose, ref } from 'vue'
import { transcribeAudio } from '../api/asr'

export type VoicePhase = 'idle' | 'recording' | 'transcribing'

interface Options {
  /** 转写成功：把文字交给调用方（一般是填进输入框） */
  onResult: (text: string) => void
  /** 任一步失败：给一句能显示给人看的话 */
  onError?: (message: string) => void
}

/** 波形保留多少根柱子。50ms 一根 → 约 4 秒的视野。 */
const WAVE_BARS = 80

export function useVoiceInput(opts: Options) {
  const phase = ref<VoicePhase>('idle')
  /** 录音已进行的秒数，只用于按钮上的计时显示 */
  const seconds = ref(0)
  /**
   * 实时电平历史，0..1 的浮点数组，**最新的在末尾**。
   *
   * 波形图直接吃这个数组：每一格是一帧（约 50ms）的音量峰值。
   * 长度由 `WAVE_BARS` 固定，滚动追加 —— 这样画图那边不用管时间轴，
   * 数组的下标就是柱子的下标。
   */
  const levels = ref<number[]>([])

  let recorder: MediaRecorder | null = null
  let stream: MediaStream | null = null
  let chunks: Blob[] = []
  let timer: ReturnType<typeof setInterval> | null = null
  let audioCtx: AudioContext | null = null
  let analyser: AnalyserNode | null = null
  let waveTimer: ReturnType<typeof setInterval> | null = null

  function fail(message: string) {
    phase.value = 'idle'
    opts.onError?.(message)
  }

  /** 停掉麦克风、电平采样和计时器。**幂等**：失败分支和正常分支都会调它。 */
  function cleanup() {
    if (timer !== null) {
      clearInterval(timer)
      timer = null
    }
    if (waveTimer !== null) {
      clearInterval(waveTimer)
      waveTimer = null
    }
    // 关掉 AudioContext 就断了「麦克风 → 分析节点」这条链路；
    // 不关的话每次录音都会留下一个活着的音频图。
    if (audioCtx) {
      void audioCtx.close().catch(() => {})
      audioCtx = null
    }
    analyser = null
    if (stream) {
      // 不停掉的话浏览器标签页上会一直亮着录音红点
      stream.getTracks().forEach(t => t.stop())
      stream = null
    }
    recorder = null
    chunks = []
  }

  /** 开始录音。已经是 recording/transcribing 时**什么都不做**（防连点）。 */
  async function start() {
    if (phase.value !== 'idle') return

    let media: MediaStream
    try {
      media = await navigator.mediaDevices.getUserMedia({ audio: true })
    } catch (e) {
      // 用户拒绝授权 / 没有麦克风 / 非安全上下文（http 且非 localhost）
      // 在这一步都会走到，文案里点明最常见的那一个。
      fail(
        e instanceof DOMException && e.name === 'NotAllowedError'
          ? '没有麦克风权限，请在浏览器地址栏允许后重试'
          : '打不开麦克风（需要 localhost 或 HTTPS，且设备有麦克风）',
      )
      return
    }

    stream = media
    chunks = []
    const rec = new MediaRecorder(media)
    recorder = rec

    rec.ondataavailable = e => {
      if (e.data.size > 0) chunks.push(e.data)
    }

    rec.onstop = () => {
      const blob = new Blob(chunks, { type: rec.mimeType || 'audio/webm' })
      cleanup()

      if (blob.size === 0) {
        fail('没有录到声音')
        return
      }

      phase.value = 'transcribing'
      transcribeAudio(blob)
        .then(text => {
          phase.value = 'idle'
          if (!text) {
            // 服务端正常返回但一个字都没有：说清楚，而不是静默地什么都不填
            opts.onError?.('没有识别到语音内容')
            return
          }
          opts.onResult(text)
        })
        .catch((e: unknown) => {
          fail(e instanceof Error ? e.message : '转写失败')
        })
    }

    rec.start()
    phase.value = 'recording'
    seconds.value = 0
    levels.value = []
    timer = setInterval(() => {
      seconds.value += 1
    }, 1000)

    // ── 波形：麦克风 → AnalyserNode，每 50ms 取一次峰值 ──
    // 用 AnalyserNode 而不是从 MediaRecorder 的 Blob 解 —— 后者要等录完才有数据，
    // 而波形要的是「现在声音有多大」。
    try {
      const Ctx = window.AudioContext ?? (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext
      audioCtx = new Ctx()
      const src = audioCtx.createMediaStreamSource(media)
      analyser = audioCtx.createAnalyser()
      // fftSize 小一点：这里只需要时域的包络，不需要频谱分辨率
      analyser.fftSize = 512
      src.connect(analyser)

      const buf = new Uint8Array(analyser.fftSize)
      waveTimer = setInterval(() => {
        if (!analyser) return
        analyser.getByteTimeDomainData(buf)
        // 波形是绕 128 上下摆动的，取最大偏离量当这一帧的音量
        let peak = 0
        for (let i = 0; i < buf.length; i++) {
          const v = Math.abs((buf[i] ?? 128) - 128)
          if (v > peak) peak = v
        }
        // 归一化到 0..1，并抬一点低电平，免得正常说话时柱子矮得看不见
        const level = Math.min(1, (peak / 128) ** 0.7)
        levels.value = [...levels.value, level].slice(-WAVE_BARS)
      }, 50)
    } catch {
      // 拿不到 AudioContext 只是没有波形，录音本身不受影响 —— 不阻断
    }
  }

  /** 停止录音并开始转写。 */
  function stop() {
    if (phase.value !== 'recording') return
    // `onstop` 里统一做清理和转写，这里只管叫停
    recorder?.stop()
  }

  /** 按钮的唯一入口：按状态决定开始还是停止。 */
  function toggle() {
    if (phase.value === 'idle') void start()
    else if (phase.value === 'recording') stop()
    // transcribing 时忽略点击 —— 上传已经在跑了，再点只会让人以为没反应
  }

  // 组件卸载时把麦克风放掉，否则热更新会堆积一堆活着的媒体流
  onScopeDispose(() => {
    if (recorder && recorder.state !== 'inactive') recorder.stop()
    cleanup()
  })

  return { phase, seconds, levels, start, stop, toggle }
}
