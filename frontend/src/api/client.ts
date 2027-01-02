// 统一的 HTTP 客户端。所有 /api 请求都走这里，不直接用 fetch。

import axios, { AxiosError } from 'axios'

/** 后端错误：message 是响应体文本，status 是 HTTP 状态码。 */
export class ApiError extends Error {
  status: number
  constructor(message: string, status: number) {
    super(message)
    this.name = 'ApiError'
    this.status = status
  }
}

export const http = axios.create({
  // 同源，走 vite 代理。
  baseURL: '',
  headers: { 'Content-Type': 'application/json' },
})

http.interceptors.response.use(
  (resp) => resp,
  (err: AxiosError) => {
    const res = err.response
    if (!res) return Promise.reject(err)
    const text =
      typeof res.data === 'string' && res.data
        ? res.data
        : (res.data as { error?: string } | null)?.error || err.message
    return Promise.reject(new ApiError(text || `HTTP ${res.status}`, res.status))
  },
)

/** 请求体：直接给对象即可（axios 会按 `Content-Type: application/json` 序列化），
 * FormData 原样透传；传字符串时为兼容旧调用点（能 parse 就 parse）。 */
export type Body = BodyInit | Record<string, unknown> | unknown[] | object | null | undefined

/** `req` 的 init：body 放宽成可直接给对象。 */
export type ReqInit = Omit<RequestInit, 'body'> & { body?: Body }

/** GET/POST/PUT/PATCH/DELETE 的简单封装：直接拿 data，204 返回 undefined。 */
export async function req<T>(url: string, init?: ReqInit): Promise<T> {
  const method = (init?.method ?? 'GET').toUpperCase()
  const resp = await http.request<T>({
    url,
    method,
    headers: formHeaders(init),
    // init.body 可能是对象（直接给）、JSON 字符串，也可能已经是 FormData。
    data: parseBody(init?.body),
  })
  if (resp.status === 204) return undefined as T
  return resp.data
}

/**
 * 发送 FormData 时要把全局默认的 `Content-Type: application/json` 抹掉，
 * 否则浏览器不会自己生成 `multipart/form-data; boundary=...` 那段头，
 * axum 的 Multipart 解析器会报 `Invalid boundary`。
 */
function formHeaders(init?: ReqInit): Record<string, string> | undefined {
  const isForm = typeof FormData !== 'undefined' && init?.body instanceof FormData
  if (!isForm) return init?.headers as Record<string, string> | undefined
  return { ...(init?.headers as Record<string, string> | undefined), 'Content-Type': '' }
}

function parseBody(body: Body): unknown {
  if (typeof body !== 'string') return body
  try {
    return JSON.parse(body)
  } catch {
    return body
  }
}

export default http

/**
 * 给「自己判 `resp.ok` 和状态码」的老代码用：返回一个**不会被 axios 拦截器
 * 拒绝** 的 `Response`，2xx/非 2xx 都由调用方自己判。
 *
 * 只给 chat.ts 这种需要细分 409/404 语义、还要读原始响应体的调用点用。
 * 新代码直接用 `req`。
 */
export async function httpFetch(url: string, init?: RequestInit): Promise<Response> {
  const method = (init?.method ?? 'GET').toUpperCase()
  const resp = await http.request<unknown>({
    url,
    method,
    headers: formHeaders(init),
    data: parseBody(init?.body),
    validateStatus: () => true,
  })
  const body =
    resp.status === 204 || resp.data === undefined || resp.data === null
      ? ''
      : typeof resp.data === 'string'
        ? resp.data
        : JSON.stringify(resp.data)
  return new Response(body, {
    status: resp.status,
    statusText: resp.statusText,
    headers: { 'Content-Type': 'application/json' },
  })
}
