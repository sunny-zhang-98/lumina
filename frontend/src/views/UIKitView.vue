<script setup lang="ts">
/**
 * 项目 UI 规范演示页 —— 只读示范，不接入导航。
 * 直接访问 /dev/ui-kit 查看。
 *
 * 只演示「一轮合理用法」：页面骨架 / 列表 / 表单 / 按钮 / 状态块 / 页头。
 * 组件的真实定义在 assets/tokens.css + assets/ui.css + 各 *.vue 的 scoped 样式里。
 */
import { ref } from 'vue'

/** 页面骨架里的选中项（演示用）。 */
const activeScene = ref('write-code')

/** 表单演示用。 */
const form = ref({
  name: 'write-code',
  title: '写代码',
  inherit: true,
  onlyInherit: false,
  desc: '',
})
</script>

<template>
  <div class="kit">
    <!-- ═══════════ 页头：一行标题 + 右侧操作 ═══════════ -->
    <header class="kit-head">
      <h1 class="kit-h1">UI 规范</h1>
      <div class="kit-head-ops">
        <button class="ds-btn ds-btn--ghost ds-btn--sm">次要</button>
        <button class="ds-btn ds-btn--primary ds-btn--sm">保存</button>
      </div>
    </header>

    <!-- ═══════════ 1. 页面骨架：侧栏 + 主区 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">1 · 页面骨架 <code>sidebar + main</code></h2>
      <p class="kit-note">
        所有管理页都是这个骨架：左侧 220–240px 的列表，右侧 <code>flex:1</code> 的内容区，
        外层 <code>gap: 16px; padding: 16px</code>。主区内部再分 tab / 列表 + 详情。
      </p>

      <div class="kit-frame">
        <!-- 侧栏 -->
        <aside class="k-sidebar">
          <div class="k-side-head">
            <span>列表</span>
            <button class="ds-btn ds-btn--primary ds-btn--xs">＋ 新建</button>
          </div>
          <div class="k-list">
            <div
              v-for="s in ['write-code', 'review', 'deploy']"
              :key="s"
              class="ds-item"
              :class="{ active: activeScene === s }"
              @click="activeScene = s"
            >
              <div class="ds-item__title">
                <span class="ds-item__name">{{ s }}</span>
                <span v-if="s === 'review'" class="ds-tag ds-tag--warn">仅继承</span>
              </div>
              <div class="ds-item__sub">{{ s }} · 3 个场景</div>
            </div>
          </div>
        </aside>

        <!-- 主区 -->
        <main class="k-main">
          <div class="k-main-head">
            <div class="k-crumbs">SOP / {{ activeScene }}</div>
            <div class="k-main-ops">
              <button class="ds-btn ds-btn--ghost ds-btn--sm">编辑</button>
              <button class="ds-btn ds-btn--danger ds-btn--sm">删除</button>
            </div>
          </div>
          <div class="k-main-body">
            <p class="kit-note">这里是主内容区。</p>
          </div>
        </main>
      </div>
    </section>

    <!-- ═══════════ 2. 列表项 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">2 · 列表项 <code>.ds-item</code></h2>
      <p class="kit-note">
        两行文字 + 可选的标签/徽标。样式在 <code>ui.css</code>，
        <code>SopsView</code> 的 SOP / 工具 / 策略列表和 <code>SopSceneEditor</code> 的场景列表都改用了它。
        变体 <code>.ds-item--inline</code> 是单行版（横排标题 + 标记），用于没有副信息的场景列表。
      </p>

      <div class="kit-row">
        <div class="k-list kit-list-box">
          <div class="ds-item active">
            <div class="ds-item__title">
              <span class="ds-item__name">fs_read_file</span>
              <span class="ds-tag ds-tag--info">工具</span>
            </div>
            <div class="ds-item__sub">读文件 · success</div>
          </div>
          <div class="ds-item">
            <div class="ds-item__title">
              <span class="ds-item__name">fs_write_file</span>
            </div>
            <div class="ds-item__sub">写文件 · 需确认</div>
          </div>
          <div class="ds-item bad">
            <div class="ds-item__title">
              <span class="ds-item__name">fs_delete_file</span>
              <span class="ds-tag ds-tag--danger">危险</span>
            </div>
            <div class="ds-item__sub">删除 · 未授权</div>
          </div>
          <div class="ds-item ds-item--inline">
            <span class="ds-item__name">write-code</span>
            <span class="ds-item__flag">入口</span>
          </div>
        </div>
      </div>
    </section>

    <!-- ═══════════ 3. 表单行 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">3 · 表单行 <code>.d-form</code></h2>
      <p class="kit-note">
        统一用 <code>grid-template-columns: 84px 1fr</code>，标签右对齐；
        一行一个字段，不用 <code>el-form</code>（会带一堆覆盖样式）。
      </p>

      <div class="kit-frame d-form">
        <div class="d-form-row">
          <span class="d-form-lbl">名称</span>
          <div class="d-form-ctl">
            <input v-model="form.name" class="ds-input" placeholder="scene 名" />
          </div>
        </div>
        <div class="d-form-row">
          <span class="d-form-lbl">标题</span>
          <div class="d-form-ctl">
            <input v-model="form.title" class="ds-input" />
          </div>
        </div>
        <div class="d-form-row">
          <span class="d-form-lbl">说明</span>
          <div class="d-form-ctl">
            <textarea v-model="form.desc" class="ds-textarea" placeholder="一句话说明" />
          </div>
        </div>
        <div class="d-form-row">
          <span class="d-form-lbl">选项</span>
          <div class="d-form-ctl">
            <label class="ds-switch">
              <input v-model="form.inherit" type="checkbox" />
              <span class="ds-switch__track" />
              <span class="ds-switch__label">继承父场景</span>
            </label>
            <label class="ds-switch">
              <input v-model="form.onlyInherit" type="checkbox" />
              <span class="ds-switch__track" />
              <span class="ds-switch__label">仅继承（不能入栈）</span>
            </label>
          </div>
        </div>
      </div>
    </section>

    <!-- ═══════════ 4. 按钮 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">4 · 按钮 <code>.ds-btn</code></h2>
      <p class="kit-note">
        用 <code>ui.css</code> 里的 <code>ds-btn</code>，不要再写 <code>el-button</code> 让两套样式共存。
        尺寸用 <code>--xs</code>、<code>--sm</code>、<code>--lg</code>。
      </p>
      <div class="kit-row kit-wrap">
        <button class="ds-btn">默认</button>
        <button class="ds-btn ds-btn--primary">主操作</button>
        <button class="ds-btn ds-btn--ghost">幽灵</button>
        <button class="ds-btn ds-btn--danger">危险（描边）</button>
        <button class="ds-btn ds-btn--solid-danger">危险（实心）</button>
        <button class="ds-btn ds-btn--success">成功</button>
        <button class="ds-btn ds-btn--sm">sm</button>
        <button class="ds-btn ds-btn--xs">xs</button>
        <button class="ds-btn" disabled>禁用</button>
      </div>
      <p class="kit-note">
        规则：<b>主操作上限一个</b>；危险操作（删除）永远放最右，且必须是描边或实心的
        <code>danger</code>，不要用红色文字假装按钮。
      </p>
    </section>

    <!-- ═══════════ 5. 状态块 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">5 · 状态块</h2>
      <p class="kit-note">
        所有「非正常」状态都有固定容器，不临时拼 div：<code>.d-status--error</code>、
        <code>--empty</code>、<code>--loading</code>、<code>--hint</code>。
      </p>

      <div class="kit-col">
        <div class="d-status d-status--error">
          <div class="d-status-title">这个 SOP 有问题：</div>
          <ul class="d-status-list">
            <li>scene「deploy」没有出口节点</li>
            <li>工具 fs_delete_file 不存在</li>
          </ul>
        </div>
        <div class="d-status d-status--empty">还没有 SOP。</div>
        <div class="d-status d-status--hint">按 <code>/</code> 打开命令列表，按 <code>?</code> 看快捷键。</div>
        <div class="d-status d-status--loading">正在加载…</div>
      </div>
    </section>

    <!-- ═══════════ 6. 标签 / 徽章 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">6 · 标签与徽章</h2>
      <p class="kit-note">
        <code>.ds-tag</code> 用于局部标记（类型、状态），<code>.ds-badge</code> 用于计数或
        带圆点的状态指示。二者都是药丸形，不掺圆角矩形。
      </p>
      <div class="kit-row kit-wrap">
        <span class="ds-tag">默认</span>
        <span class="ds-tag ds-tag--info">info</span>
        <span class="ds-tag ds-tag--success">success</span>
        <span class="ds-tag ds-tag--warn">warn</span>
        <span class="ds-tag ds-tag--danger">danger</span>
        <span class="ds-badge">12</span>
        <span class="ds-badge ds-badge--solid">新建</span>
        <span class="ds-badge ds-badge--dot">已连接</span>
      </div>
    </section>

    <!-- ═══════════ 7. 规则速查 ═══════════ -->
    <section class="kit-sec">
      <h2 class="kit-h2">7 · 硬规则</h2>
      <ul class="kit-rules">
        <li><b>颜色只用 token</b>：不要出现 <code>#fff</code>、<code>rgba(0,0,0,.2)</code> 这类字面量，
          统一用 <code>var(--ds-*)</code>，否则切换亮色主题时会出问题。</li>
        <li><b>间距只用 4 的倍数</b>：<code>4 / 8 / 12 / 16 / 24</code>，
          行内边距固定 <code>8px 10px</code>，容器间隙固定 <code>gap: 4px</code> 或 <code>16px</code>。</li>
        <li><b>圆角三档</b>：<code>--ds-r-sm</code>（列表项）、<code>--ds-r-md</code>（输入框/按钮）、
          <code>--ds-r-lg</code>（卡片/面板）。</li>
        <li><b>字号四档</b>：<code>0.72rem</code>（辅助信息）、<code>0.85rem</code>（列表主文）、
          <code>1rem</code>（页头标题）、<code>1.4rem</code>（大标题）。</li>
        <li><b>不写 <code>!important</code></b>——需要提高优先级就提高选择器层级。</li>
        <li><b>单个组件内自成体系</b>：scoped 样式里不许再出现全局选择器；
          共享的样式一律进 <code>ui.css</code> 并加 <code>ds-</code> 前缀。</li>
        <li><b>不重复定义</b>：同一套「两行文字 + 选中态」只允许存在一份（见 2），
          不要在组件里再抄一遍。</li>
      </ul>
    </section>
  </div>
</template>

<style scoped>
/* ══════════ 页面骨架 ══════════ */
.kit {
  height: 100%;
  overflow: auto;
  padding: 24px 28px;
  display: flex;
  flex-direction: column;
  gap: 28px;
  box-sizing: border-box;
}

.kit-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--ds-border);
}
.kit-h1 {
  font-size: 1.4rem;
  color: var(--ds-text-strong);
  font-weight: 600;
}
.kit-head-ops {
  display: flex;
  gap: 8px;
}

.kit-sec {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.kit-h2 {
  font-size: 1rem;
  color: var(--ds-text-strong);
  font-weight: 600;
}
.kit-h2 code,
.kit-note code {
  font-family: var(--ds-font-mono);
  font-size: 0.78rem;
  color: var(--ds-text-soft);
  background: var(--ds-surface-muted);
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
}
.kit-note {
  font-size: 0.82rem;
  color: var(--ds-text-soft);
  line-height: 1.6;
  max-width: 72ch;
}

/* 外框：演示骨架用，带描边让区块边界可见 —— 真实页面不算这个边框 */
.kit-frame {
  display: flex;
  gap: 16px;
  padding: 16px;
  border: 1px dashed var(--ds-border-strong);
  border-radius: var(--ds-r-lg);
  background: var(--ds-surface-muted);
}

/* ══════════ 骨架演示：侧栏 + 主区 ══════════ */
.k-sidebar {
  width: 220px;
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.k-side-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 0.85rem;
  font-weight: 600;
  color: var(--ds-text-strong);
}
.k-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
}
.k-list-box {
  width: 240px;
}

/* ══════════ 列表项 ══════════ */
.k-list-box {
  width: 240px;
}

/* ══════════ 主区 ══════════ */
.k-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  background: var(--ds-surface);
  border: 1px solid var(--ds-border);
  border-radius: var(--ds-r-md);
  padding: 12px 14px;
}
.k-main-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--ds-border);
}
.k-crumbs {
  font-size: 0.85rem;
  color: var(--ds-text-soft);
  font-family: var(--ds-font-mono);
}
.k-main-ops {
  display: flex;
  gap: 8px;
}
.k-main-body {
  flex: 1;
  min-height: 60px;
}

/* ══════════ 表单行 ══════════ */
.d-form {
  flex-direction: column;
  gap: 12px;
  padding: 16px 18px;
}
.d-form-row {
  display: grid;
  grid-template-columns: 84px 1fr;
  align-items: start;
  gap: 12px;
}
.d-form-lbl {
  font-size: 0.82rem;
  color: var(--ds-text-soft);
  text-align: right;
  padding-top: 9px;
  line-height: 1.3;
}
.d-form-ctl {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

/* ══════════ 状态块 ══════════ */
.kit-col {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.d-status {
  padding: 8px 12px;
  border-radius: var(--ds-r-sm);
  font-size: 0.8rem;
  line-height: 1.55;
  border: 1px solid transparent;
}
.d-status--error {
  border-color: var(--ds-danger-border);
  background: var(--ds-danger-bg);
  color: var(--ds-danger);
}
.d-status--empty {
  text-align: center;
  color: var(--ds-text-dim);
  padding: 16px;
  border-color: var(--ds-border);
  background: var(--ds-surface-2);
}
.d-status--hint {
  color: var(--ds-text-soft);
  background: var(--ds-surface-muted);
  border-color: var(--ds-border);
}
.d-status--loading {
  color: var(--ds-text-soft);
  background: var(--ds-surface-muted);
  border-color: var(--ds-border);
}
.d-status-title {
  font-weight: 600;
  margin-bottom: 4px;
}
.d-status-list {
  margin: 0;
  padding-left: 18px;
  line-height: 1.5;
}

/* ══════════ 行 / 规则 ══════════ */
.kit-row {
  display: flex;
  align-items: flex-start;
  gap: 12px;
}
.kit-wrap {
  flex-wrap: wrap;
}
.kit-rules {
  margin: 0;
  padding-left: 20px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 0.82rem;
  color: var(--ds-text-soft);
  line-height: 1.6;
  max-width: 84ch;
}
.kit-rules b {
  color: var(--ds-text);
}
.kit-rules code {
  font-family: var(--ds-font-mono);
  font-size: 0.76rem;
  color: var(--ds-text-soft);
  background: var(--ds-surface-muted);
  padding: 1px 5px;
  border-radius: var(--ds-r-sm);
}
</style>
