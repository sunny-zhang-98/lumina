// 语音转文字：把一段录音丢给本机的 FunASR 服务，拿回文本。
//
// 走 `/api/asr`，和其他所有接口同一个前缀 —— 于是 dev 的 Vite 代理、生产的
// 同源请求都用现成的那条规则，不用为语音单开一条。路径最终由后端的
// `/api/asr/*` 反代（`src/api/asr.rs`）转到 FunASR。
//
// 服务是 OpenAI 兼容的 `/v1/audio/transcriptions`（multipart 上传），
// 所以字段名是 OpenAI 那一套：`file` + `model`。`model` 必须显式带 ——
// 那个服务的默认值来自启动参数，不是请求默认值。

/** 转写用的模型别名。`sensevoice` 是唯一预加载好的那个（见 `/v1/models` 的 ready）。 */
const ASR_MODEL = 'sensevoice'

/**
 * 把一段音频转成文字。
 *
 * `blob` 一般来自 `MediaRecorder`，是 `audio/webm`。文件名里的后缀只是给服务端
 * 一个提示，FunASR 那边靠 ffmpeg 嗅探真实格式。
 *
 * 失败一律抛 —— 调用方要能把「没转出来」和「转出来是空串」分开显示。
 */
export async function transcribeAudio(blob: Blob): Promise<string> {
  const form = new FormData()
  form.append('file', blob, 'recording.webm')
  form.append('model', ASR_MODEL)

  const resp = await fetch('/api/asr/v1/audio/transcriptions', {
    method: 'POST',
    body: form,
  })
  if (!resp.ok) {
    // 把响应体带出来：服务端 500 时会写一句原因（模型没加载 / 解码失败），
    // 只有状态码的话，排查时只能靠猜。
    const detail = await resp.text().catch(() => '')
    throw new Error(`转写失败（${resp.status}）${detail ? '：' + detail : ''}`)
  }

  const data = (await resp.json()) as { text?: string }
  return (data.text ?? '').trim()
}
