/**
 * 只读目录浏览。后端见 `src/api/fs.rs`。
 *
 * 它是**不受会话沙箱限制**的一条通路 —— 选工作目录的时候还没有工作目录。
 * 只列目录，不读文件内容、不写不删。
 */
import { ref } from 'vue'

export interface DirEntry {
  name: string
  /** 绝对路径（后端已 canonicalize） */
  path: string
}

export interface DirListing {
  /** 当前目录的绝对路径。已 canonicalize，所以点「上一层」前后自洽。 */
  path: string
  /** 上一级；已在根目录时为 null */
  parent: string | null
  home: string | null
  dirs: DirEntry[]
  /** 子目录超过上限被截断了。要在界面上如实说，否则用户以为目录就这么几个 */
  truncated: boolean
}

/** 列一个目录的子目录。`path` 省略 = home。`~` 由后端展开。 */
export async function listDirs(path?: string | null): Promise<DirListing> {
  const q = path ? `?path=${encodeURIComponent(path)}` : ''
  const resp = await fetch(`/api/fs/list${q}`)
  if (!resp.ok) throw new Error(await resp.text())
  return resp.json()
}

/** 组件间共享的「上次浏览到哪儿」—— 每次点开都从 home 重来太烦。 */
export const lastBrowsedPath = ref<string | null>(null)

export interface RecentDir {
  /** 路径原样（可能是符号链接，不 canonicalize） */
  path: string
  /** 最近一次被哪个会话用到，ISO 时间 */
  last_used: string
  /** 还有几个会话指着它 */
  uses: number
}

/**
 * 最近用过的工作目录，按最近活动倒序；没有时返回 `[]`。
 *
 * 数据来自后端会话表，不是本地缓存：换浏览器还在，删掉会话就消失。
 */
export async function recentDirs(): Promise<RecentDir[]> {
  const resp = await fetch('/api/fs/recent')
  if (!resp.ok) throw new Error(await resp.text())
  return resp.json()
}
