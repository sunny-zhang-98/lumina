<script setup lang="ts">
/**
 * 统一图标出口 —— 底层是 @element-plus/icons-vue。
 *
 * 为什么不在业务里直接 import 图标组件：
 * 1. 换图标集只需改这一个文件；
 * 2. 名字与视觉语义解耦（业务说 `name="target"`，不关心底层叫 Aim）；
 * 3. 尺寸/颜色统一走 currentColor + 1em，跟字号自然对齐。
 *
 * 用法：<Icon name="chat" /> / <Icon name="chat" :size="18" />
 * 状态圆点（原来是状态表情字符）不要用图标，交给 CSS，见 assets/experience.css 的 .status-dot。
 */
import type { Component } from 'vue'
import { computed } from 'vue'
import {
  Aim,
  ArrowLeft,
  ArrowRight,
  Bell,
  Box,
  ChatDotRound,
  ChatLineRound,
  Check,
  CircleCheck,
  CircleClose,
  Clock,
  Close,
  Coin,
  Collection,
  CollectionTag,
  Connection,
  Cpu,
  DataAnalysis,
  Delete,
  EditPen,
  Fold,
  Folder,
  House,
  Lightning,
  List,
  Lock,
  MagicStick,
  Memo,
  Microphone,
  Money,
  Moon,
  MuteNotification,
  Operation,
  Picture,
  Plus,
  Refresh,
  Scissor,
  Search,
  SetUp,
  Setting,
  Share,
  Star,
  Sunny,
  Top,
  TrendCharts,
  User,
  View,
  Warning,
  WarnTriangleFilled,
} from '@element-plus/icons-vue'

const MAP: Record<string, Component> = {
  // 导航 / 系统
  chat: ChatDotRound,
  instructions: Collection,
  tools: Operation,
  settings: Setting,
  experience: DataAnalysis,
  // 经验系统
  idea: Sunny,
  capital: Coin,
  target: Aim,
  conclusion: Memo,
  // 主题 / 折叠
  themeLight: Sunny,
  themeDark: Moon,
  expand: ArrowRight,
  collapse: ArrowLeft,
  // 通用动作
  edit: EditPen,
  delete: Delete,
  close: Close,
  search: Search,
  check: Check,
  checkCircle: CircleCheck,
  closeCircle: CircleClose,
  warn: Warning,
  warnFilled: WarnTriangleFilled,
  plus: Plus,
  refresh: Refresh,
  up: Top,
  // 业务语义
  lock: Lock,
  view: View,
  user: User,
  agent: Cpu,
  money: Money,
  tag: CollectionTag,
  urgent: Lightning,
  star: Star,
  difficulty: TrendCharts,
  clock: Clock,
  list: List,
  graph: Share,
  magic: MagicStick,
  home: House,
  folder: Folder,
  box: Box,
  plugin: Connection,
  image: Picture,
  mic: Microphone,
  sound: Bell,
  mute: MuteNotification,
  think: ChatLineRound,
  mode: SetUp,
  compress: Fold,
  shorten: Scissor,
}

const props = withDefaults(
  defineProps<{
    /** MAP 里的键名 */
    name: string
    /** 尺寸，默认 1em（跟随字号） */
    size?: string | number
  }>(),
  { size: '1em' },
)

const cmp = computed<Component | undefined>(() => MAP[props.name])
const style = computed(() => ({ width: toCss(props.size), height: toCss(props.size) }))

function toCss(v: string | number): string {
  return typeof v === 'number' ? `${v}px` : v
}
</script>

<template>
  <component :is="cmp" v-if="cmp" class="ic" :style="style" aria-hidden="true" />
</template>

<style scoped>
.ic {
  fill: currentColor;
  flex-shrink: 0;
  vertical-align: -0.125em;
}
</style>
