<script setup lang="ts">
/**
 * 模型设置页：读写数据目录里的 `providers.yaml`。
 *
 * 保存是**整份替换**：后端校验 → 原子落盘 → 热替换 ModelResolver，不用重启。
 * 后端见 `src/api/config.rs`。
 */
import { onMounted, ref } from 'vue'
import { ElMessage, ElMessageBox } from 'element-plus'
import {
  getProviders,
  saveProviders,
  type ModelDef,
  type ProviderDef,
} from '@/api/providers'

const providers = ref<ProviderDef[]>([])
const configPath = ref('')
const loading = ref(false)
const saving = ref(false)

/** 哪些厂商的 api_key 当前可见（key 是 provider.id） */
const keyVisible = ref<Record<string, boolean>>({})

function blankProvider(): ProviderDef {
  return {
    id: '',
    label: '',
    base_url: 'https://',
    api_key: '',
    models: [{ id: '', label: '' }],
  }
}

function blankModel(): ModelDef {
  return { id: '', label: '', vision: false }
}

async function load(): Promise<void> {
  loading.value = true
  try {
    const data = await getProviders()
    providers.value = data.providers
    configPath.value = data.path
  } catch (e) {
    ElMessage.error(`加载失败：${e}`)
  } finally {
    loading.value = false
  }
}

async function save(): Promise<void> {
  saving.value = true
  try {
    // `kind` 的空串归一成「不传」：后端是 Option<String>，收到 "" 会变成 Some("")，
    // 那样「没选类别」就不再是 chat 了。
    //
    // 模型对象**整份展开**而不是逐字段重建 —— 上次就是因为白名单只挑了
    // id/label/kind，把 `vision` 静默丢了，保存一次全模型的图都变 `[图片]`。
    const payload = {
      providers: providers.value.map((p) => ({
        ...p,
        models: p.models.map((m) => {
          const { kind, ...rest } = m
          return {
            ...rest,
            ...(kind ? { kind } : {}),
            vision: Boolean(m.vision),
          }
        }),
      })),
    }
    const r = await saveProviders(payload)
    ElMessage.success(`已保存，默认模型：${r.default}`)
  } catch (e) {
    // 后端校验失败会返回中文原因，直接展示
    ElMessage.error(String(e))
  } finally {
    saving.value = false
  }
}

function addProvider(): void {
  providers.value.push(blankProvider())
}

async function removeProvider(idx: number): Promise<void> {
  const p = providers.value[idx]
  if (!p) return
  try {
    await ElMessageBox.confirm(
      `确定删除提供商「${p.label || p.id || '未命名'}」及其全部模型？`,
      '删除确认',
      { type: 'warning' },
    )
    providers.value.splice(idx, 1)
  } catch {
    // 用户取消
  }
}

function addModel(p: ProviderDef): void {
  p.models.push(blankModel())
}

function removeModel(p: ProviderDef, idx: number): void {
  p.models.splice(idx, 1)
}

async function copyPath(): Promise<void> {
  try {
    await navigator.clipboard.writeText(configPath.value)
    ElMessage.success('路径已复制')
  } catch {
    ElMessage.warning('浏览器不允许剪贴板，请手动复制')
  }
}

onMounted(load)
</script>

<template>
  <div class="providers-page" v-loading="loading">
    <header class="page-head">
      <h2>模型设置</h2>
      <div class="actions">
        <el-button @click="addProvider">+ 添加提供商</el-button>
        <el-button type="primary" :loading="saving" @click="save">保存</el-button>
      </div>
    </header>

    <div class="config-path">
      <span class="label">配置文件：</span>
      <code>{{ configPath || '（加载中）' }}</code>
      <el-button link type="primary" @click="copyPath">复制</el-button>
    </div>

    <el-alert
      type="info"
      :closable="false"
      show-icon
      title="api_key 可直接写明文，也可写 ${ENV_NAME} 引用环境变量；保存后无需重启，下一次对话即生效。"
      class="tip"
    />

    <el-empty v-if="!providers.length" description="还没有任何提供商" />

    <el-card v-for="(p, pi) in providers" :key="pi" class="provider-card" shadow="never">
      <template #header>
        <div class="card-head">
          <span class="title">{{ p.label || p.id || '新提供商' }}</span>
          <el-button link type="danger" @click="removeProvider(pi)">删除</el-button>
        </div>
      </template>

      <el-form label-width="96px" label-position="left">
        <el-form-item label="标识">
          <el-input v-model="p.id" placeholder="小写字母 / 数字 / 连字符，如 deepseek" />
        </el-form-item>
        <el-form-item label="显示名">
          <el-input v-model="p.label" placeholder="如 DeepSeek" />
        </el-form-item>
        <el-form-item label="Base URL">
          <el-input v-model="p.base_url" placeholder="https://api.example.com/anthropic" />
        </el-form-item>
        <el-form-item label="API Key">
          <div class="key-row">
            <el-input
              v-model="p.api_key"
              :type="keyVisible[p.id] ? 'text' : 'password'"
              placeholder="留空 = 不鉴权（如本地 LM Studio）"
              show-password
            />
          </div>
        </el-form-item>

        <el-form-item label="模型">
          <div class="models">
            <div v-for="(m, mi) in p.models" :key="mi" class="model-row">
              <el-input v-model="m.id" placeholder="模型标识，如 deepseek-v4-pro" />
              <el-input v-model="m.label" placeholder="显示名，如 DeepSeek Pro" />
              <el-select v-model="m.kind" placeholder="chat" clearable class="kind">
                <el-option label="chat" value="" />
                <el-option label="embedding" value="embedding" />
              </el-select>
              <el-switch v-model="m.vision" title="支持图片输入（vision）" />
              <el-button link type="danger" @click="removeModel(p, mi)">删</el-button>
            </div>
            <el-button link type="primary" @click="addModel(p)">+ 添加模型</el-button>
          </div>
        </el-form-item>
      </el-form>
    </el-card>
  </div>
</template>

<style scoped>
.providers-page {
  padding: 20px 24px;
  max-width: 900px;
}
.page-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 12px;
}
.page-head h2 {
  margin: 0;
}
.config-path {
  font-size: 13px;
  color: var(--ds-text-soft);
  margin-bottom: 12px;
  display: flex;
  align-items: center;
  gap: 6px;
}
.config-path code {
  background: var(--ds-surface-2);
  padding: 2px 6px;
  border-radius: 3px;
  word-break: break-all;
}
.tip {
  margin-bottom: 16px;
}
.provider-card {
  margin-bottom: 16px;
}
.card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.card-head .title {
  font-weight: 600;
}
.models {
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
}
.model-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 110px 48px 40px;
  gap: 8px;
  align-items: center;
}
.key-row {
  width: 100%;
}
</style>
