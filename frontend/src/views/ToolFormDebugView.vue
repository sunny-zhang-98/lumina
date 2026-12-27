<script setup lang="ts">
/**
 * 临时调试图：把 ToolFormPanel 直接用一份 schema 渲染出来，看 JSON Forms 的行为。
 * 用完删。
 */
import { ref } from 'vue'
import ToolFormPanel from '@/components/input/ToolFormPanel.vue'
import type { ToolSuggestion } from '@/api/quickActions'

/** 简单：array of string（fs.read_many）。 */
const toolReadMany = ref<ToolSuggestion>({
  tool: 'fs.read_many',
  api_name: 'fs_read_many',
  chinese_name: '批量读取',
  description: '一次性读取多个文件的内容',
  parameters: {
    type: 'object',
    properties: {
      paths: {
        type: 'array',
        description: '要读取的文件路径列表（相对工作目录）',
        items: { type: 'string' },
      },
    },
    required: ['paths'],
  },
  params: {},
  use_count: 0,
  from_history: false,
})

/** 复杂：嵌套对象 + array of object + enum + number + boolean + 必填。 */
const toolComplex = ref<ToolSuggestion>({
  tool: 'gitlab.create_issue',
  api_name: 'gitlab_create_issue',
  chinese_name: '创建工单',
  description: '在 GitLab 上建一个 issue，可选标签、指派人、附件',
  parameters: {
    type: 'object',
    properties: {
      project: {
        type: 'string',
        description: '项目路径，形如 group/repo',
      },
      title: {
        type: 'string',
        description: '工单标题',
      },
      body: {
        type: 'string',
        description: '正文（markdown）',
      },
      priority: {
        type: 'string',
        enum: ['low', 'normal', 'high', 'urgent'],
        description: '优先级',
      },
      confidential: {
        type: 'boolean',
        description: '是否机密',
      },
      estimate_hours: {
        type: 'number',
        description: '预估工时',
      },
      labels: {
        type: 'array',
        items: { type: 'string' },
        description: '标签列表',
      },
      assignees: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            username: { type: 'string', description: '用户名' },
            role: { type: 'string', enum: ['author', 'reviewer'], description: '角色' },
          },
          required: ['username'],
        },
        description: '指派人',
      },
      attachments: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            name: { type: 'string' },
            path: { type: 'string' },
            size: { type: 'number' },
          },
        },
        description: '附件',
      },
    },
    required: ['project', 'title'],
  },
  params: {},
  use_count: 0,
  from_history: false,
})

const valuesSimple = ref<Record<string, unknown>>({})
const valuesComplex = ref<Record<string, unknown>>({})

function onSimple(key: string, value: unknown): void {
  valuesSimple.value = { ...valuesSimple.value, [key]: value }
}
function onComplex(key: string, value: unknown): void {
  valuesComplex.value = { ...valuesComplex.value, [key]: value }
}
</script>

<template>
  <div style="padding: 24px; max-width: 760px">
    <h3>简单：{{ toolReadMany.tool }}</h3>
    <ToolFormPanel
      :tool="toolReadMany"
      :values="valuesSimple"
      :busy="false"
      @update-field="onSimple"
      @submit="() => {}"
      @cancel="() => {}"
    />
    <pre>{{ JSON.stringify(valuesSimple, null, 2) }}</pre>

    <h3>复杂：{{ toolComplex.tool }}</h3>
    <ToolFormPanel
      :tool="toolComplex"
      :values="valuesComplex"
      :busy="false"
      @update-field="onComplex"
      @submit="() => {}"
      @cancel="() => {}"
    />
    <pre>{{ JSON.stringify(valuesComplex, null, 2) }}</pre>
  </div>
</template>
