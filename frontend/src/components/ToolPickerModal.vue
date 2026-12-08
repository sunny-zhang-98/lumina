<script setup lang="ts">
/**
 * 工具选择弹窗。
 *
 * 独立的可搜索列表 —— 代替原来塞在角色面板里的 <select>。
 * 只展示尚未选中的工具，点击即加入（不回关，方便连续挑几个），
 * 具体加进哪个列表由父组件在 pick 里决定。
 *
 * 两级结构：
 * - **服务**（左导航）—— 工具从哪来：内置，或某个插件。一级区分。
 * - **组**（清单里的标题）—— 工具是干什么的：文件 / 系统 / 网络…
 * - **详情**（就地展开）—— 完整描述与参数表。列表卡片只放决定「点不点」的信息。
 */
import { computed, ref, watch } from 'vue'
import { ElDialog } from 'element-plus'
import 'element-plus/es/components/dialog/style/css'
import type { ToolDef, ToolParam } from '@/api/chat'

const props = defineProps<{
  visible: boolean
  allTools: ToolDef[]
  /** 已选中的工具名，用来从候选里排除 */
  existing: string[]
}>()

const emit = defineEmits<{
  'update:visible': [visible: boolean]
  pick: [name: string]
}>()

const keyword = ref('')

/** ElDialog 的双向绑定，桥接到 `visible` prop / `update:visible` 事件。 */
const dialogVisible = computed({
  get: () => props.visible,
  set: (v: boolean) => emit('update:visible', v),
})

/**
 * 正在看详情的那个工具；`null` = 列表态。
 *
 * 详情**就地展开在同一个弹窗里**，不叠第二层弹窗 —— 叠窗会带来「关闭哪一个」
 * 的心智负担，而且详情本来就是这个弹窗内部的一个层级。因为列表已经把「已选中」
 * 的工具排除掉了，所以进到详情的一定是还没加过的，底下的「添加」按钮永远有效。
 */
const detail = ref<ToolDef | null>(null)

watch(
  () => props.visible,
  (v) => {
    if (v) {
      keyword.value = ''
      detail.value = null
      // 每次重开都从「全部」起步：留着上次的服务选择，会让人以为工具就这么多
      activeService.value = ALL_SERVICES
    }
  },
)

const available = computed(() => {
  const taken = new Set(props.existing)
  const kw = keyword.value.trim().toLowerCase()
  return props.allTools.filter((t) => {
    if (taken.has(t.name)) return false
    if (!kw) return true
    return (
      t.name.toLowerCase().includes(kw) ||
      t.chinese_name.toLowerCase().includes(kw) ||
      (t.group ?? '').toLowerCase().includes(kw) ||
      (t.description ?? '').toLowerCase().includes(kw)
    )
  })
})

// ── 服务：工具的提供方 ────────────────────────────────────────────────────
//
// 导航的一级是**服务**，二级才是组。这是两件不同的事：
// 服务回答「这工具从哪来」，组回答「它是干什么的」。
//
// 之前只有「组」这一层，而且**跨服务合并同名组** —— 某个插件声明了 `文件.写入`，
// 它就和内置的文件工具挤进同一个标题下，除了逐个看徽标就分不出谁是谁。加上
// 服务这一层，来源恒定在导航上写着，扫一眼就知道自己在谁的地盘里。

/** 「全部」这个伪服务。用下划线开头，插件 id 撞不上。 */
const ALL_SERVICES = '__all__'
/** 内置工具的服务 id。同样下划线开头，和任何插件 id 都不冲突。 */
const BUILTIN_SERVICE = '__builtin__'

/**
 * 工具属于哪个服务。
 *
 * 插件本来就是各自独立的进程 / 连接，这条边界是现成的，不需要另外维护一张表。
 */
function serviceOf(t: ToolDef): string {
  return t.plugin_id ?? BUILTIN_SERVICE
}

function serviceLabel(id: string): string {
  return id === BUILTIN_SERVICE ? '内置' : id
}

/** 服务次序：内置永远第一，插件按 id。导航和分组标题共用，免得两处对不上。 */
function compareService(a: string, b: string): number {
  if (a === b) return 0
  if (a === BUILTIN_SERVICE) return -1
  if (b === BUILTIN_SERVICE) return 1
  return a.localeCompare(b)
}

/** 导航当前选中的服务，默认「全部」。 */
const activeService = ref<string>(ALL_SERVICES)

/**
 * 左侧导航的服务清单。
 *
 * **从 `allTools` 推导，不是从 `available`** —— 服务这一层必须稳定：跟着搜索
 * 结果或「都加完了」整条消失的话，导航会在你眼皮底下跳来跳去。跳的是计数，不是条目。
 *
 * 计数为 0 的服务**照列不误**，只是压暗。它回答的是「这个服务有 8 个工具，你全加了」，
 * 藏起来就变成「这个服务没了」，反而让人去别处找。
 */
const services = computed(() => {
  const total = new Map<string, number>()
  for (const t of props.allTools) {
    const id = serviceOf(t)
    total.set(id, (total.get(id) ?? 0) + 1)
  }
  const avail = new Map<string, number>()
  for (const t of available.value) {
    const id = serviceOf(t)
    avail.set(id, (avail.get(id) ?? 0) + 1)
  }
  return [...total.entries()]
    .map(([id, count]) => ({
      id,
      label: serviceLabel(id),
      total: count,
      available: avail.get(id) ?? 0,
    }))
    .sort((a, b) => compareService(a.id, b.id))
})

/** 插件离线后它的服务会整个消失，选中项得跟着回到「全部」，不然界面是空的还找不着北。 */
watch(services, (list) => {
  if (activeService.value !== ALL_SERVICES && !list.some((s) => s.id === activeService.value)) {
    activeService.value = ALL_SERVICES
  }
})

const activeServiceLabel = computed(() =>
  activeService.value === ALL_SERVICES ? '全部' : serviceLabel(activeService.value),
)

/** 当前服务范围内的候选。选「全部」时不筛。 */
const scoped = computed(() =>
  activeService.value === ALL_SERVICES
    ? available.value
    : available.value.filter((t) => serviceOf(t) === activeService.value),
)

const emptyText = computed(() => {
  if (keyword.value.trim()) return '没有匹配的工具'
  if (activeService.value !== ALL_SERVICES) return `「${activeServiceLabel.value}」的工具都已添加`
  return '所有工具都已添加'
})

/**
 * 分组标题。
 *
 * 优先用工具自己声明的 `group` 的第一段；**没声明就回落到命名空间** —— 也就是
 * `fs.read_file` 归到 `fs`、`editor.insert_text` 归到 `editor`。这条回落让分组
 * 在任何插件声明 `group` 之前就已经生效：今天那张平表直接变成有结构的三组
 * （文件 / 系统 / 网络），而不是等插件作者改代码。
 *
 * 同名分组**不跨服务合并**：`sections` 的 key 里带着服务，所以内置的「文件」和
 * 某个插件声明的「文件」是两摊。来源由左侧导航那一级负责交代。
 */
function sectionOf(t: ToolDef): string {
  const g = (t.group ?? '').trim()
  if (g) return g.split('.')[0]!.trim()
  // 工具名一定是 `ns.local` 形状（后端 `validate_tool_name` 保证），第一个点即分界
  return t.name.split('.')[0] ?? t.name
}

/** 工具自己声明的完整分组路径，形如 `"文件.读取"`；未声明返回空串。 */
function groupOf(t: ToolDef): string {
  return (t.group ?? '').trim()
}

/**
 * 分组路径里**第一段之后**的部分 —— 也就是标题上被吃掉的那截。
 *
 * 标题取第一段（`文件`），于是 `"文件.读取"` 的 `读取` 本来谁都不显示。这里把它
 * 单独拎出来渲染，读起来就是「文件 › 读取」。只有一段时返回空串 —— 那种情况下
 * 标题已经把它整个显示了，再写一遍是噪音。
 */
function groupTail(t: ToolDef): string {
  const g = groupOf(t)
  if (!g) return ''
  const i = g.indexOf('.')
  return i < 0 ? '' : g.slice(i + 1).trim()
}

/**
 * 分组后的候选清单。
 *
 * 组内按 `(group, chinese_name, name)` 排序 —— `group` 的**第二段在这里起作用**：
 * 声明了 `"文件.读取"` / `"文件.写入"` 的工具会各自聚在一起，读的挨着读的、
 * 写的挨着写的。标题上不显示第二段（用户要的是「标题 + 平铺」），但它决定了次序。
 */
const sections = computed(() => {
  // key 里带上服务，所以不同服务下同名的组**不会**并到一起 —— 这正是导航那一级
  // 要解决的问题：内置的「文件」和某个插件声明的「文件」得一目了然是两摊。
  const byGroup = new Map<string, { service: string; title: string; tools: ToolDef[] }>()
  for (const t of scoped.value) {
    const service = serviceOf(t)
    const title = sectionOf(t)
    const key = JSON.stringify([service, title])
    const hit = byGroup.get(key)
    if (hit) hit.tools.push(t)
    else byGroup.set(key, { service, title, tools: [t] })
  }
  return [...byGroup.values()]
    .sort((a, b) => compareService(a.service, b.service) || a.title.localeCompare(b.title, 'zh'))
    .map(({ service, title, tools }) => ({
      key: JSON.stringify([service, title]),
      serviceLabel: serviceLabel(service),
      title,
      // 标题是回落来的（整组没人声明 group）还是真有声明 —— 给标题加个标记，
      // 免得把「插件根本没声明」误当成「声明成了这样」
      fallback: tools.every((t) => !groupOf(t)),
      tools: tools.sort(
        (a, b) =>
          (a.group ?? '').localeCompare(b.group ?? '', 'zh') ||
          a.chinese_name.localeCompare(b.chinese_name, 'zh') ||
          a.name.localeCompare(b.name),
      ),
    }))
})

/**
 * 标题上要不要带服务名。只有「全部」视图需要 —— 那时屏幕上同时有好几个服务的东西。
 * 选中了某个服务，导航上已经写着你在地盘里，标题再重复一遍是废话。
 */
const showServiceInHeader = computed(() => activeService.value === ALL_SERVICES)

/**
 * 分组标题整个藏掉。
 *
 * 只在「选中单个服务 + 该服务只有一个组」时成立：导航是服务名、组名又是它自己
 * （插件没声明 group 时就是回落到命名空间），标题会读成「echo / echo」。组的信息
 * 没有丢 —— 每张卡片上本来就带着分组路径。
 */
const hiddenGroupHeader = computed(() => !showServiceInHeader.value && sections.value.length <= 1)

function close(): void {
  emit('update:visible', false)
}

function pick(name: string): void {
  emit('pick', name)
}

function openDetail(t: ToolDef): void {
  detail.value = t
}

function backToList(): void {
  detail.value = null
}

/**
 * 从详情里添加。加完**退回列表**而不是留在详情 —— 工具一旦加过就从候选里消失了，
 * 停在它自己的详情页上会显得这个页面失去了意义；退回列表才接得上「连续添加」。
 */
function addFromDetail(): void {
  if (!detail.value) return
  pick(detail.value.name)
  detail.value = null
}

/**
 * 参数表的行。数据源就是 `ToolDef.parameters` —— 那份发给 LLM 的 JSON Schema。
 *
 * 这些内容在列表卡片上正是被 clamp 吃掉的部分（「参数怎么填、什么必填」），
 * 它们属于「决定要用之后」的时刻，所以详情视图是它们唯一该出现的地方。
 */
interface ParamRow {
  name: string
  type: string
  required: boolean
  desc: string
}

/** 把 JSON Schema 的类型写成一行人话：枚举铺开、数组写成 `T[]`。 */
function typeLabel(p: ToolParam): string {
  if (p.enum?.length) return p.enum.map((v) => JSON.stringify(v)).join(' | ')
  const t = Array.isArray(p.type) ? p.type.join(' | ') : (p.type ?? 'any')
  if (t === 'array' && p.items?.type) return `${p.items.type}[]`
  return t
}

/**
 * 参数行。顺序**沿用 schema 里的声明顺序**（`Object.entries` 保序）而不是排序 ——
 * 作者把 `path` 写在第一个是有意的，必填项通常也在前，重排只会添乱。
 */
function paramRows(t: ToolDef): ParamRow[] {
  const schema = t.parameters
  const props = schema?.properties
  if (!props) return []
  const required = new Set(schema?.required ?? [])
  return Object.entries(props).map(([name, p]) => ({
    name,
    type: typeLabel(p),
    required: required.has(name),
    desc: p.description ?? '',
  }))
}

const detailParams = computed(() => (detail.value ? paramRows(detail.value) : []))
const detailRequired = computed(() => detailParams.value.filter((p) => p.required).length)
</script>

<template>
  <ElDialog
    v-model="dialogVisible"
    width="1080px"
    top="6vh"
    append-to-body
    destroy-on-close
    class="tool-picker-dialog"
  >
    <template #header>
      <div class="modal-header">
        <div class="header-text">
          <!-- 详情态用面包屑，不换标题 —— 让人知道这只是同一件事的下一层，不是另一个弹窗 -->
          <h2 v-if="detail" class="header-crumb">
            <button class="btn btn-ghost" title="返回列表" @click="backToList">‹</button>
            <span class="crumb-root">添加工具</span>
            <span class="crumb-sep">›</span>
            <span class="crumb-leaf">{{ detail.chinese_name }}</span>
          </h2>
          <h2 v-else>添加工具</h2>
          <p class="header-sub" v-if="detail">
            <code class="crumb-name">{{ detail.name }}</code>
          </p>
          <p class="header-sub" v-else>
            {{ scoped.length }} 个可选 · {{ sections.length }} 个分组
          </p>
        </div>
      </div>
    </template>

    <div class="modal-card">

        <div class="modal-search" v-if="!detail">
          <span class="search-icon"><Icon name="search" :size="14" /></span>
          <input
            v-model="keyword"
            class="search-input"
            placeholder="搜索工具名 / 中文名 / 分组 / 描述…"
            autofocus
          />
          <button v-if="keyword" class="search-clear" @click="keyword = ''"><Icon name="close" :size="12" /></button>
        </div>

        <!-- ── 列表态：左侧服务导航 + 右侧工具清单 ──────────────────── -->
        <div class="modal-main" v-if="!detail">
          <aside class="service-nav">
            <button
              class="svc-item"
              :class="{ active: activeService === ALL_SERVICES }"
              @click="activeService = ALL_SERVICES"
            >
              <span class="svc-label">全部</span>
              <span class="svc-count">{{ available.length }}</span>
            </button>

            <div class="svc-divider"></div>
            <div class="svc-section-label">按服务</div>

            <!-- 计数是**跨服务**的：搜索时每个服务各命中几个一目了然，可以顺着点进去缩小范围 -->
            <button
              v-for="s in services"
              :key="s.id"
              class="svc-item"
              :class="{ active: activeService === s.id, 'is-empty': s.available === 0 }"
              :title="`${s.label} · 共 ${s.total} 个工具`"
              @click="activeService = s.id"
            >
              <span class="svc-dot" :class="{ plugin: s.id !== BUILTIN_SERVICE }"></span>
              <span class="svc-label">{{ s.label }}</span>
              <span class="svc-count">{{ s.available }}</span>
            </button>
          </aside>

          <div class="modal-body">
            <div v-if="scoped.length === 0" class="modal-empty">{{ emptyText }}</div>

            <section v-for="sec in sections" :key="sec.key" class="tool-group">
              <!-- 只在「全部」视图出现：那里同时有好几个服务的东西，标题得自报家门 -->
              <h3 class="tool-group-title" v-if="!hiddenGroupHeader">
                <template v-if="showServiceInHeader && sec.serviceLabel !== sec.title">
                  <span class="group-service">{{ sec.serviceLabel }}</span>
                  <span class="group-sep">›</span>
                </template>
                <span class="group-name">{{ sec.title }}</span>
                <span class="group-count">{{ sec.tools.length }}</span>
                <span v-if="sec.fallback" class="group-fallback">未声明分组 · 按命名空间归拢</span>
              </h3>
              <div class="tool-grid">
                <!-- 卡片本体（点一下加入）和「详情」是**兄弟**，不是父子：外层已经是
                   <button>，往里再塞一个按钮是非法嵌套。所以外面包一层只负责边框和
                   hover 的壳，视觉上仍是一张卡。 -->
                <div v-for="t in sec.tools" :key="t.name" class="tool-option-wrap">
                  <button class="tool-option" @click="pick(t.name)">
                    <div class="tool-option-main">
                      <div class="tool-option-head">
                        <code class="tool-option-name">{{ t.name }}</code>
                        <span class="tool-option-cn">{{ t.chinese_name }}</span>
                        <span v-if="t.source === 'plugin'" class="tool-option-badge plugin">
                          {{ t.plugin_id ?? '插件' }}
                        </span>
                        <span v-else-if="t.source === 'lua'" class="tool-option-badge lua">软工具</span>
                        <span v-else class="tool-option-badge builtin">内置</span>
                      </div>
                      <!-- 分组路径。标题只取第一段，被吃掉的那截（读取/写入/标注…）在这儿露出来 -->
                      <div class="tool-option-meta">
                        <template v-if="groupOf(t)">
                          <span class="group-seg">{{ sec.title }}</span>
                          <template v-if="groupTail(t)">
                            <span class="group-sep">›</span>
                            <span class="group-seg tail">{{ groupTail(t) }}</span>
                          </template>
                        </template>
                        <span v-else class="group-none">未声明分组 · 回落到命名空间</span>
                      </div>
                      <!-- 只有摘要：完整描述与参数在详情里（见 `detail` 那一支） -->
                      <div class="tool-option-desc" v-if="t.description">{{ t.description }}</div>
                    </div>
                    <span class="tool-option-add">＋</span>
                  </button>
                  <button class="tool-detail-btn" title="查看完整说明与参数" @click="openDetail(t)">
                    详情
                  </button>
                </div>
              </div>
            </section>
          </div>
        </div>

        <!-- ── 详情态 ───────────────────────────────────────────────── -->
        <div class="modal-body detail-body" v-else>
          <div class="detail-hero">
            <div class="detail-title">
              <h3>{{ detail.chinese_name }}</h3>
              <span v-if="detail.source === 'plugin'" class="tool-option-badge plugin">
                来自插件 {{ detail.plugin_id ?? '（未知）' }}
              </span>
              <span v-else-if="detail.source === 'lua'" class="tool-option-badge lua">软工具</span>
              <span v-else class="tool-option-badge builtin">内置工具</span>
            </div>
            <div class="tool-option-meta">
              <template v-if="groupOf(detail)">
                <span class="group-seg">{{ sectionOf(detail) }}</span>
                <template v-if="groupTail(detail)">
                  <span class="group-sep">›</span>
                  <span class="group-seg tail">{{ groupTail(detail) }}</span>
                </template>
              </template>
              <span v-else class="group-none">未声明分组 · 回落到命名空间</span>
            </div>
          </div>

          <section class="detail-section">
            <h4 class="detail-label">说明</h4>
            <p class="detail-desc" :class="{ 'is-empty': !detail.description }">
              {{ detail.description || '该工具没有提供描述。' }}
            </p>
          </section>

          <section class="detail-section">
            <h4 class="detail-label">
              参数
              <span class="detail-count" v-if="detailParams.length">
                {{ detailParams.length }} 个 · 必填 {{ detailRequired }} 个
              </span>
            </h4>
            <p v-if="!detailParams.length" class="detail-none">该工具不需要参数。</p>
            <table v-else class="param-table">
              <thead>
                <tr>
                  <th class="col-name">参数</th>
                  <th class="col-type">类型</th>
                  <th class="col-req">必填</th>
                  <th>说明</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="p in detailParams" :key="p.name">
                  <td>
                    <code class="param-name">{{ p.name }}</code>
                  </td>
                  <td>
                    <span class="param-type">{{ p.type }}</span>
                  </td>
                  <td>
                    <span v-if="p.required" class="param-req">必填</span>
                    <span v-else class="param-opt">可选</span>
                  </td>
                  <td class="param-desc">{{ p.desc || '—' }}</td>
                </tr>
              </tbody>
            </table>
          </section>
        </div>
    </div>

    <template #footer>
      <div class="modal-footer">
        <template v-if="detail">
          <span class="footer-hint">加入后回到列表，可继续挑</span>
          <div class="footer-actions">
            <button class="btn-ghost" @click="backToList">返回列表</button>
            <button class="btn btn-primary" @click="addFromDetail">＋ 添加此工具</button>
          </div>
        </template>
        <template v-else>
          <span class="footer-hint">点击工具即可加入，可连续添加</span>
          <button class="btn btn-primary" @click="close">完成</button>
        </template>
      </div>
    </template>
  </ElDialog>
</template>

<style scoped>
/* ElDialog 的 body 默认有 padding，这里内容自己管边距 */
:deep(.el-dialog__body) {
  padding: 0;
}
:deep(.el-dialog__header) {
  padding: 0;
  margin: 0;
}
.modal-card {
  background: var(--ds-surface);
  height: 70vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.modal-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  padding: 0;
  background: var(--ds-surface);
  flex-shrink: 0;
}

.modal-header h2 {
  font-size: 1.3rem;
  margin: 0;
  letter-spacing: -0.01em;
  color: var(--ds-text-strong);
}

.header-sub {
  margin: 5px 0 0;
  font-size: 0.8rem;
  color: var(--ds-text-dim);
}

/* ── 详情态的表头（面包屑） ─────────────────────────────────────── */

.header-crumb {
  display: flex;
  align-items: center;
  gap: 7px;
}



.crumb-root {
  color: var(--ds-text-dim);
  font-weight: 500;
}

.crumb-sep {
  color: var(--ds-border-strong);
  font-weight: 400;
}

.crumb-leaf {
  color: var(--ds-text-strong);
}

.crumb-name {
  font-family: var(--ds-font-mono);
  font-size: 0.76rem;
  background: var(--ds-surface-2);
  color: var(--ds-text);
  border-radius: var(--ds-r-sm);
  padding: 1px 7px;
}

/* ── 搜索 ───────────────────────────────────────────────────────── */

.modal-search {
  position: relative;
  padding: 8px 24px 10px;
  flex-shrink: 0;
}

.search-icon {
  position: absolute;
  left: 36px;
  top: 50%;
  transform: translateY(-40%);
  font-size: 0.85rem;
  opacity: 0.5;
  pointer-events: none;
}

.search-input {
  width: 100%;
  padding: 11px 40px 11px 38px;
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  font-size: 0.9rem;
  font-family: inherit;
  outline: none;
  box-sizing: border-box;
  background: var(--ds-surface);
  transition: all 0.15s;
}

.search-input:focus {
  border-color: var(--ds-primary);
  background: var(--ds-surface);
  box-shadow: 0 0 0 3px var(--ds-focus-ring);
}

.search-clear {
  position: absolute;
  right: 34px;
  top: 50%;
  transform: translateY(-40%);
  background: none;
  border: none;
  cursor: pointer;
  color: var(--ds-text-dim);
  font-size: 0.8rem;
  padding: 3px 6px;
  border-radius: var(--ds-r-sm);
}

.search-clear:hover {
  background: var(--ds-surface-2);
  color: var(--ds-text);
}

/* ── 列表：左导航 + 右清单 ──────────────────────────────────────── */

/* `min-height: 0` 是必须的 —— 不加的话 flex 子项的最小尺寸是内容高度，
   底下两个 overflow-y: auto 就永远不滚动，而是把整个弹窗撑破 */
.modal-main {
  display: flex;
  flex: 1;
  min-height: 0;
}

.service-nav {
  flex-shrink: 0;
  width: 178px;
  padding: 6px 10px 20px 16px;
  overflow-y: auto;
  border-right: 1px solid var(--ds-border);
  background: var(--ds-surface);
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.svc-item {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  text-align: left;
  background: none;
  border: none;
  border-radius: var(--ds-r-sm);
  padding: 7px 9px;
  cursor: pointer;
  font-family: inherit;
  font-size: 0.82rem;
  color: var(--ds-text);
  transition:
    background 0.15s,
    color 0.15s;
}

.svc-item:hover {
  background: var(--ds-surface-2);
  color: var(--ds-text-strong);
}

.svc-item.active {
  background: var(--ds-primary-bg);
  color: var(--ds-primary-hover);
  font-weight: 600;
}

/* 一个工具都不剩的服务压暗但**留在这儿** —— 它说的是「都加完了」，
   不是「这个服务没了」。藏起来会让人去别处找。 */
.svc-item.is-empty {
  color: var(--ds-border-strong);
}

.svc-item.is-empty.active {
  color: var(--ds-primary);
}

.svc-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--ds-border-strong);
  flex-shrink: 0;
}

.svc-dot.plugin {
  background: var(--ds-primary);
}

.svc-item.active .svc-dot {
  background: var(--ds-primary);
}

.svc-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.svc-count {
  flex-shrink: 0;
  font-size: 0.68rem;
  font-weight: 500;
  color: var(--ds-text-dim);
  background: var(--ds-surface-2);
  border-radius: var(--ds-r-md);
  padding: 0 7px;
  line-height: 1.7;
}

.svc-item.active .svc-count {
  background: var(--ds-primary-bg);
  color: var(--ds-primary-hover);
}

.svc-divider {
  height: 1px;
  background: var(--ds-border);
  margin: 7px 4px;
}

.svc-section-label {
  font-size: 0.68rem;
  color: var(--ds-text-dim);
  letter-spacing: 0.08em;
  padding: 5px 9px 3px;
}

.modal-body {
  overflow-y: auto;
  padding: 4px 30px 26px;
  flex: 1;
  min-width: 0;
}

.modal-empty {
  text-align: center;
  color: var(--ds-text-dim);
  padding: 60px 0;
  font-size: 0.92rem;
}

.tool-group + .tool-group {
  margin-top: 22px;
}

/* 分组标题：粘在滚动容器顶部，滚长列表时不至于不知道自己在哪一组 */
.tool-group-title {
  position: sticky;
  top: 0;
  z-index: 2;
  margin: 0 0 10px;
  padding: 10px 0 8px;
  display: flex;
  align-items: baseline;
  gap: 9px;
  font-size: 0.95rem;
  font-weight: 600;
  color: var(--ds-text-strong);
  background: var(--ds-surface);
  border-bottom: 1px solid var(--ds-border);
}

/* 只有「全部」视图才出现的一级：服务。压暗压小，别跟组名抢 —— 它只是说明来源 */
.group-service {
  font-size: 0.78rem;
  font-weight: 500;
  color: var(--ds-text-dim);
}

.group-name {
  letter-spacing: 0.01em;
}

.group-count {
  font-size: 0.72rem;
  font-weight: 500;
  color: var(--ds-text-soft);
  background: var(--ds-surface-2);
  border-radius: var(--ds-r-md);
  padding: 1px 8px;
}

/* 整组没人声明 group 时点破 —— 否则会把回落的命名空间误当成声明过的分组 */
.group-fallback {
  margin-left: auto;
  font-size: 0.7rem;
  font-weight: 400;
  color: var(--ds-warning);
  background: var(--ds-warning-bg);
  border: 1px solid var(--ds-warning-border);
  border-radius: var(--ds-r-sm);
  padding: 1px 7px;
}

.tool-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
  gap: 10px;
}

/* 卡片外壳。边框、圆角、hover 全在这一层，里面两个按钮各自透明 ——
   视觉上仍是一张卡，结构上是合法的「兄弟按钮」（见模板里的注释）。 */
.tool-option-wrap {
  display: flex;
  align-items: stretch;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  transition:
    border-color 0.15s,
    box-shadow 0.15s,
    transform 0.15s;
}

.tool-option-wrap:hover {
  border-color: var(--ds-primary);
  box-shadow: 0 4px 14px var(--ds-primary-glow);
  transform: translateY(-1px);
}

.tool-option {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: flex-start;
  gap: 10px;
  text-align: left;
  background: none;
  border: none;
  border-radius: var(--ds-r-md) 0 0 var(--ds-r-md);
  padding: 13px 15px;
  cursor: pointer;
  font-family: inherit;
}

.tool-option:focus-visible,
.tool-detail-btn:focus-visible {
  outline: 2px solid var(--ds-primary);
  outline-offset: -2px;
}

/* 详情入口。常驻但极轻（不跟「＋」抢注意力），卡片被指向时才浮上来 ——
   `:focus-within` 是给键盘用户的，光靠 hover 的话 Tab 过来它会隐形。 */
.tool-detail-btn {
  flex-shrink: 0;
  align-self: stretch;
  background: none;
  border: none;
  border-left: 1px solid transparent;
  border-radius: 0 var(--ds-r-md) var(--ds-r-md) 0;
  color: var(--ds-border-strong);
  cursor: pointer;
  font-family: inherit;
  font-size: 0.7rem;
  letter-spacing: 0.05em;
  padding: 0 12px;
  transition:
    background 0.15s,
    color 0.15s,
    border-color 0.15s;
}

.tool-option-wrap:hover .tool-detail-btn,
.tool-option-wrap:focus-within .tool-detail-btn {
  color: var(--ds-text-soft);
  border-left-color: var(--ds-surface-2);
}

.tool-detail-btn:hover {
  background: var(--ds-surface);
  color: var(--ds-primary-hover);
  border-left-color: var(--ds-border);
}

.tool-option-main {
  flex: 1;
  min-width: 0;
}

.tool-option-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.tool-option-name {
  font-size: 0.79rem;
  font-family: var(--ds-font-mono);
  background: var(--ds-surface-2);
  padding: 2px 7px;
  border-radius: var(--ds-r-sm);
  color: var(--ds-text-strong);
  white-space: nowrap;
}

.tool-option-cn {
  font-size: 0.87rem;
  font-weight: 500;
  color: var(--ds-text);
}

.tool-option-badge {
  font-size: 0.66rem;
  padding: 1px 7px;
  border-radius: var(--ds-r-md);
  flex-shrink: 0;
  white-space: nowrap;
}

.tool-option-badge.builtin {
  background: var(--ds-surface-2);
  color: var(--ds-text-soft);
}

.tool-option-badge.plugin {
  background: var(--ds-primary-bg);
  color: var(--ds-primary-hover);
}

.tool-option-badge.lua {
  background: var(--ds-warning-bg, #fdf3e3);
  color: var(--ds-warning, #a15c07);
}

/* ── 分组路径 ───────────────────────────────────────────────────── */

.tool-option-meta {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-wrap: wrap;
  margin-top: 7px;
}

.group-seg {
  font-size: 0.7rem;
  font-family: var(--ds-font-mono);
  color: var(--ds-primary-hover);
  background: var(--ds-primary-bg);
  border: 1px solid var(--ds-primary-bg);
  border-radius: var(--ds-r-sm);
  padding: 0 6px;
  line-height: 1.6;
}

.group-seg.tail {
  color: var(--ds-primary);
  background: var(--ds-primary-bg);
  border-color: var(--ds-primary-bg);
}

.group-sep {
  font-size: 0.72rem;
  color: var(--ds-border-strong);
}

.group-none {
  font-size: 0.68rem;
  color: var(--ds-warning);
  background: var(--ds-warning-bg);
  border: 1px solid var(--ds-warning-border);
  border-radius: var(--ds-r-sm);
  padding: 0 6px;
  line-height: 1.6;
}

/* 这里的 clamp 是**有意的**，不是待修的截断：`description` 是发给 LLM 的文案，
   长度无界（14 字到 110 字都有），卡片高度必须有界。完整内容走详情视图。 */
.tool-option-desc {
  margin-top: 8px;
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  line-height: 1.55;
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  -webkit-box-orient: vertical;
}

.tool-option-add {
  font-size: 1.05rem;
  color: var(--ds-border-strong);
  flex-shrink: 0;
  transition: color 0.15s;
}

.tool-option-wrap:hover .tool-option-add {
  color: var(--ds-primary);
}

/* ── 详情视图 ───────────────────────────────────────────────────── */

.detail-body {
  padding: 22px 30px 30px;
}

.detail-hero {
  padding-bottom: 16px;
  border-bottom: 1px solid var(--ds-border);
}

.detail-title {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.detail-title h3 {
  margin: 0;
  font-size: 1.12rem;
  color: var(--ds-text-strong);
}

.detail-section + .detail-section {
  margin-top: 24px;
}

.detail-label {
  display: flex;
  align-items: baseline;
  gap: 9px;
  margin: 0 0 10px;
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--ds-text);
  letter-spacing: 0.03em;
}

.detail-count {
  font-size: 0.7rem;
  font-weight: 400;
  color: var(--ds-text-dim);
}

/* 完整描述，**不 clamp** —— 列表卡片上被截掉的那截（参数语义、边界情况）就是
   进详情要看的正主，这里再截一道等于白进来。 */
.detail-desc {
  margin: 0;
  font-size: 0.85rem;
  line-height: 1.75;
  color: var(--ds-text);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.detail-desc.is-empty {
  color: var(--ds-text-dim);
}

.detail-none {
  margin: 0;
  font-size: 0.82rem;
  color: var(--ds-text-dim);
}

.param-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.8rem;
  table-layout: fixed;
}

.param-table th {
  text-align: left;
  font-weight: 500;
  font-size: 0.72rem;
  color: var(--ds-text-dim);
  padding: 0 10px 7px 0;
  border-bottom: 1px solid var(--ds-border);
}

.param-table td {
  padding: 10px 10px 10px 0;
  border-bottom: 1px solid var(--ds-surface-2);
  vertical-align: top;
}

.param-table .col-name {
  width: 26%;
}

.param-table .col-type {
  width: 18%;
}

.param-table .col-req {
  width: 12%;
}

.param-name {
  font-family: var(--ds-font-mono);
  font-size: 0.77rem;
  background: var(--ds-surface-2);
  border-radius: var(--ds-r-sm);
  padding: 2px 7px;
  color: var(--ds-text-strong);
  overflow-wrap: anywhere;
}

.param-type {
  font-family: var(--ds-font-mono);
  font-size: 0.73rem;
  color: var(--ds-primary);
  overflow-wrap: anywhere;
}

.param-req,
.param-opt {
  font-size: 0.68rem;
  border-radius: var(--ds-r-md);
  padding: 1px 8px;
  white-space: nowrap;
}

.param-req {
  background: var(--ds-danger-bg);
  color: var(--ds-danger);
}

.param-opt {
  background: var(--ds-surface-2);
  color: var(--ds-text-dim);
}

.param-desc {
  color: var(--ds-text-soft);
  line-height: 1.6;
  overflow-wrap: anywhere;
}

.modal-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
}

.footer-hint {
  font-size: 0.78rem;
  color: var(--ds-text-dim);
}

.footer-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}




</style>
