<!--
  工作目录选择器。

  点开是一个弹层，可以从 home 开始随便逛，也可以直接粘贴一个路径。
  **不限制在会话的工作目录里** —— 它存在的意义就是「第一次选一个」，那时候
  还没有工作目录。真正的边界在工具调用时的沙箱，不在这儿。

  为什么不复用 `fs.list_dir` 工具：那个是给模型用的，路径被沙箱卡在会话的
  工作目录里，自己套自己。
-->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { listDirs, recentDirs, lastBrowsedPath, type DirListing, type RecentDir } from '@/api/fs'

const props = defineProps<{
  /** 当前工作目录。null = 没设，本机工具不可用 */
  modelValue: string | null
  disabled?: boolean
}>()

const emit = defineEmits<{ 'update:modelValue': [string | null] }>()

const open = ref(false)
const loading = ref(false)
const error = ref('')
const listing = ref<DirListing | null>(null)
/** 手输框里的内容。和列表分开，免得每敲一个字就打一次接口 */
const pathInput = ref('')
/** 最近用过的目录（来自后端会话表）。空则不显示这一块 */
const recent = ref<RecentDir[]>([])

/**
 * 拉「最近使用」。**失败就静默留空** —— 它只是个快捷入口，为了它弹一句
 * 红字，比没有它更打扰。
 */
async function loadRecent(): Promise<void> {
  try {
    recent.value = await recentDirs()
  } catch {
    recent.value = []
  }
}

/** 目录名太长时中间省略，保住头尾 —— 尾部才是能区分不同目录的部分 */
const shortPath = computed(() => {
  const p = props.modelValue
  if (!p) return ''
  const segs = p.split('/').filter(Boolean)
  if (segs.length <= 4) return p
  return `/${segs[0]}/…/${segs.slice(-2).join('/')}`
})

async function browse(path?: string | null): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    const l = await listDirs(path ?? lastBrowsedPath.value)
    listing.value = l
    lastBrowsedPath.value = l.path
    pathInput.value = l.path
  } catch (e) {
    // 后端把「不是目录」「无法访问」的原因写在响应体里，直接显示它 ——
    // 那些文案是照着「用户输入了什么」写的，比前端另编一套准。
    error.value = (e as Error).message
  } finally {
    loading.value = false
  }
}

function openPicker(): void {
  if (props.disabled) return
  open.value = true
  // 快捷入口和目录列表各拉各的：最近使用挂了不该拖住浏览
  void loadRecent()
  // 已经设过就从当前目录开始，否则从上次浏览到的地方（最终回落到 home）
  void browse(props.modelValue ?? lastBrowsedPath.value)
}

function choose(p: string): void {
  emit('update:modelValue', p)
  open.value = false
}

function clear(): void {
  emit('update:modelValue', null)
  open.value = false
}

/** 手输框回车：只切目录不选中，方便「先看看这里有什么」 */
async function goto(): Promise<void> {
  const v = pathInput.value.trim()
  if (v) await browse(v)
}

function goUp(): void {
  if (listing.value?.parent) void browse(listing.value.parent)
}

function goHome(): void {
  if (listing.value?.home) void browse(listing.value.home)
}

// 弹层关掉时清错误，免得下次打开先看到上一次的红字
watch(open, (v) => { if (!v) error.value = '' })
</script>

<template>
  <div class="ws-picker">
    <button
      class="ws-trigger"
      :class="{ unset: !modelValue }"
      :disabled="disabled"
      :title="modelValue || '未设置工作目录 —— 文件与命令工具不可用'"
      @click="openPicker"
    >
      <span class="ws-icon"><Icon name="folder" :size="13" /></span>
      <span class="ws-path">{{ shortPath || '选择工作目录' }}</span>
      <span v-if="modelValue" class="ws-clear" title="清空（本机工具将不可用）" @click.stop="clear">×</span>
    </button>

    <div v-if="open" class="ws-overlay" @click.self="open = false">
      <div class="ws-dialog">
        <div class="ws-head">
          <span class="ws-title">选择工作目录</span>
          <span class="ws-hint">文件与命令工具只能在这里面操作</span>
          <button class="ws-close" @click="open = false">×</button>
        </div>

        <div class="ws-nav">
          <button class="ws-btn" :disabled="!listing?.parent" title="上一层" @click="goUp">↑</button>
          <button class="ws-btn" title="回 home" @click="goHome"><Icon name="home" :size="13" /></button>
          <input
            v-model="pathInput"
            class="ws-input"
            placeholder="输入路径后回车，支持 ~"
            @keydown.enter.stop="goto"
          />
        </div>

        <div v-if="error" class="ws-error">{{ error }}</div>

        <!--
          最近用过：点一下直接选中。放在浏览列表**上面** —— 它的用处就是
          省掉浏览这一步，塞在底下等于没做。
        -->
        <div v-if="recent.length" class="ws-recent">
          <div class="ws-recent-title">最近使用</div>
          <button
            v-for="r in recent"
            :key="r.path"
            class="ws-recent-item"
            :title="`${r.path}（${r.uses} 个会话用过）`"
            @click="choose(r.path)"
          >
            <span class="ws-recent-icon"><Icon name="folder" :size="12" /></span>
            <span class="ws-recent-path">{{ r.path }}</span>
          </button>
        </div>

        <div class="ws-list">
          <div v-if="loading" class="ws-empty">加载中…</div>
          <template v-else-if="listing">
            <button
              v-for="d in listing.dirs"
              :key="d.path"
              class="ws-item"
              @click="browse(d.path)"
              @dblclick="choose(d.path)"
            >
              <span class="ws-item-icon"><Icon name="folder" :size="12" /></span>
              <span class="ws-item-name">{{ d.name }}</span>
            </button>
            <div v-if="listing.dirs.length === 0" class="ws-empty">这个目录下没有子目录</div>
            <div v-if="listing.truncated" class="ws-empty">
              子目录太多，只列出了前 {{ listing.dirs.length }} 个。可直接在上方输入完整路径。
            </div>
          </template>
        </div>

        <div class="ws-foot">
          <span class="ws-current" :title="listing?.path">{{ listing?.path }}</span>
          <button class="btn btn-primary" :disabled="!listing" @click="listing && choose(listing.path)">
            用这个目录
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ws-picker { display: inline-flex; }

.ws-trigger {
  display: inline-flex; align-items: center; gap: 5px;
  max-width: 220px; padding: 3px 8px;
  background: var(--ds-surface-2); color: var(--ds-text);
  border: 1px solid var(--ds-border); border-radius: var(--ds-r-sm);
  font: inherit; font-size: .75rem; cursor: pointer;
}
.ws-trigger:hover:not(:disabled) { background: var(--ds-surface-3); }
.ws-trigger:disabled { opacity: .5; cursor: not-allowed; }
.ws-trigger.unset { color: var(--ds-text-dim); }
.ws-path {
  overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  font-family: var(--ds-font-mono);
}
.ws-clear { opacity: .55; padding: 0 2px; }
.ws-clear:hover { opacity: 1; color: var(--ds-danger); }

.ws-overlay {
  position: fixed; inset: 0; z-index: 1200;
  display: flex; align-items: center; justify-content: center;
  background: rgba(0, 0, 0, .45);
}

.ws-dialog {
  display: flex; flex-direction: column;
  width: min(560px, 92vw); height: min(520px, 82vh);
  background: var(--ds-surface); border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-lg); box-shadow: 0 12px 40px rgba(0, 0, 0, .35);
  overflow: hidden;
}

.ws-head {
  display: flex; align-items: baseline; gap: 8px;
  padding: 12px 14px; border-bottom: 1px solid var(--ds-border);
}
.ws-title { font-weight: 600; font-size: .9rem; }
.ws-hint { font-size: .72rem; color: var(--ds-text-dim); }
.ws-close {
  margin-left: auto; background: none; border: none; cursor: pointer;
  color: var(--ds-text-dim); font-size: 1.1rem; line-height: 1;
}
.ws-close:hover { color: var(--ds-text); }

.ws-nav {
  display: flex; gap: 6px; padding: 8px 14px;
  border-bottom: 1px solid var(--ds-border);
}
.ws-btn {
  padding: 3px 9px; background: var(--ds-surface-2); color: var(--ds-text);
  border: 1px solid var(--ds-border); border-radius: var(--ds-r-sm);
  cursor: pointer; font-size: .8rem;
}
.ws-btn:disabled { opacity: .4; cursor: not-allowed; }
.ws-input {
  flex: 1; min-width: 0; padding: 4px 8px;
  background: var(--ds-surface-2); color: var(--ds-text);
  border: 1px solid var(--ds-border); border-radius: var(--ds-r-sm);
  font-family: var(--ds-font-mono); font-size: .75rem;
}

.ws-error {
  padding: 8px 14px; font-size: .75rem;
  color: var(--ds-danger); background: var(--ds-overlay-soft);
  border-bottom: 1px solid var(--ds-border);
}

.ws-list { flex: 1; overflow-y: auto; padding: 6px; }

.ws-recent {
  padding: 8px 10px 6px;
  border-bottom: 1px solid var(--ds-border);
  /* 最多占三成高度：它是捷径，不能把「接着浏览」挤出去 */
  max-height: 30%;
  overflow-y: auto;
}
.ws-recent-title {
  padding: 0 4px 4px;
  font-size: .7rem; color: var(--ds-text-dim);
}
.ws-recent-item {
  display: flex; align-items: center; gap: 7px; width: 100%;
  padding: 5px 8px; background: none; border: none; border-radius: var(--ds-r-sm);
  color: var(--ds-text); font: inherit; font-size: .78rem;
  text-align: left; cursor: pointer;
}
.ws-recent-item:hover { background: var(--ds-surface-3); }
.ws-recent-icon { flex: none; opacity: .7; }
.ws-recent-path {
  flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  font-family: var(--ds-font-mono);
}

.ws-item {
  display: flex; align-items: center; gap: 8px; width: 100%;
  padding: 6px 10px; background: none; border: none; border-radius: var(--ds-r-sm);
  color: var(--ds-text); font: inherit; font-size: .8rem;
  text-align: left; cursor: pointer;
}
.ws-item:hover { background: var(--ds-surface-3); }
.ws-item-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.ws-empty {
  padding: 14px; text-align: center;
  font-size: .75rem; color: var(--ds-text-dim);
}

.ws-foot {
  display: flex; align-items: center; gap: 10px;
  padding: 10px 14px; border-top: 1px solid var(--ds-border);
}
.ws-current {
  flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  font-family: var(--ds-font-mono); font-size: .7rem; color: var(--ds-text-dim);
}
</style>
