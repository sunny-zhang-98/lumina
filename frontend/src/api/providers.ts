// 模型配置（providers.yaml）：类型与请求。后端见 `src/api/config.rs`。

export interface ModelDef {
  id: string
  label: string
  /** chat（缺省）/ embedding */
  kind?: string
  /** 是否接受图片输入。缺省 = false（见 src/config.rs ModelDef）。 */
  vision?: boolean
}

export interface ProviderDef {
  id: string
  label: string
  base_url: string
  /** 明文，或 `${ENV_NAME}` 形式的环境变量引用 */
  api_key: string
  models: ModelDef[]
}

export interface ProvidersConfig {
  providers: ProviderDef[]
}

export interface ProvidersConfigResp {
  /** 配置文件实际路径，方便用户去备份 */
  path: string
  providers: ProviderDef[]
}

export interface SaveResult {
  ok: boolean
  path: string
  /** 保存后的默认模型（provider:model） */
  default: string
}

async function readError(resp: Response): Promise<string> {
  try {
    const t = await resp.text()
    return t || resp.statusText
  } catch {
    return resp.statusText
  }
}

/** GET /api/config/providers —— 含 api_key 明文，供设置页回填 */
export async function getProviders(): Promise<ProvidersConfigResp> {
  const resp = await fetch('/api/config/providers')
  if (!resp.ok) throw new Error(await readError(resp))
  return resp.json()
}

/** PUT /api/config/providers —— 整份替换，落盘并热生效 */
export async function saveProviders(cfg: ProvidersConfig): Promise<SaveResult> {
  const resp = await fetch('/api/config/providers', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(cfg),
  })
  if (!resp.ok) throw new Error(await readError(resp))
  return resp.json()
}
