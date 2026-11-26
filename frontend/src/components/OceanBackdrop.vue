<script setup lang="ts">
/**
 * 深海基底海浪 —— 全局背景，挂在 App.vue 上，铺在所有页面最底层。
 *
 * 结构：天空层 + 海平面（圆滑正弦波）+ 4 层水下波纹，
 * 每层波纹上铺一层随机涌动的文字（由 JS 驱动上下涌动）。
 *
 * 海平面高度由 CSS 变量 --ds-sea-level 控制（默认 22%）。
 */
import { onMounted, onUnmounted } from 'vue'

const CHARS =
  '~∼≈·∙°˙ˑ∘⋯∴＿—‥⁘⌇●○◆◇✦✧˚◦⌁≋≃≀' +
  '经验方向目标灵感结论行动指南知识沉淀复盘洞察架构设计系统数据模型算法' +
  '深海浪潮涌流波动光梦幻静谧探索发现创造连接生长呼吸' +
  'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ' +
  '0123456789' +
  '+-=<>/\\|_[]{}().,;:!?@#$%^&*'

const PER_LAYER = 260 // 每层字符数

interface Particle { el: HTMLSpanElement; x: number; phase: number; amp: number; speed: number }
interface Layer { particles: Particle[]; depth: number }

let rafId = 0

onMounted(() => {
  // 为每层（海平面 + 4 层水下）生成一套随机字符
  const layers: Layer[] = []
  document.querySelectorAll<HTMLElement>('.ocean .charwave').forEach((container, li) => {
    const particles: Particle[] = []
    for (let i = 0; i < PER_LAYER; i++) {
      const s = document.createElement('span')
      s.textContent = CHARS[Math.floor(Math.random() * CHARS.length)] ?? ''
      s.style.fontSize = 16 + Math.random() * 14 + 'px'
      container.appendChild(s)
      particles.push({
        el: s,
        x: (i / PER_LAYER) * 100,
        phase: Math.random() * Math.PI * 2,
        amp: 10 + Math.random() * 14,
        speed: 1.1 + Math.random() * 1.3,
      })
    }
    layers.push({ particles, depth: li })
  })

  const animate = (t: number) => {
    const time = t / 1000
    for (const { particles, depth } of layers) {
      for (const p of particles) {
        // 横向流动交给 CSS 动画，这里只做上下涌动
        const wave = Math.sin(p.phase + p.x * 0.4 + time * p.speed)
        const y = wave * p.amp * (1 - depth * 0.12)
        const crest = (wave + 1) / 2
        p.el.style.left = p.x + '%'
        p.el.style.top = '50%'
        p.el.style.transform = `translateY(${y}px) scale(${0.85 + crest * 0.3})`
        p.el.style.opacity = String(0.5 + crest * 0.4)
      }
    }
    rafId = requestAnimationFrame(animate)
  }
  rafId = requestAnimationFrame(animate)
})

onUnmounted(() => cancelAnimationFrame(rafId))
</script>

<template>
  <div class="ocean" aria-hidden="true">
    <div class="sky"></div>

    <!-- 海平面：圆滑正弦波 -->
    <div class="layer sea-surface">
      <svg viewBox="0 0 1200 40" preserveAspectRatio="none">
        <path
          d="M0,20 C100,2 180,34 300,20 C420,6 500,34 620,20 C740,6 820,34 940,20 C1060,6 1140,34 1200,20"
          fill="none" stroke="var(--ds-wave-line)" stroke-width="2" stroke-linecap="round"
        />
      </svg>
      <div class="charwave"></div>
    </div>

    <!-- 水下波纹：一层层往下，更细更淡，每层都铺文字 -->
    <div class="layer under w1">
      <svg viewBox="0 0 1200 40" preserveAspectRatio="none">
        <path d="M0,20 C60,8 120,32 180,20 C240,8 300,32 360,20 C420,8 480,32 540,20 C600,8 660,32 720,20 C780,8 840,32 900,20 C960,8 1020,32 1080,20 C1140,8 1200,32 1260,20"
          fill="none" stroke="var(--ds-wave-line)" stroke-width="1.4" />
      </svg>
      <div class="charwave"></div>
    </div>
    <div class="layer under w2">
      <svg viewBox="0 0 1200 40" preserveAspectRatio="none">
        <path d="M0,20 C60,8 120,32 180,20 C240,8 300,32 360,20 C420,8 480,32 540,20 C600,8 660,32 720,20 C780,8 840,32 900,20 C960,8 1020,32 1080,20 C1140,8 1200,32 1260,20"
          fill="none" stroke="var(--ds-wave-line)" stroke-width="1.2" />
      </svg>
      <div class="charwave"></div>
    </div>
    <div class="layer under w3">
      <svg viewBox="0 0 1200 40" preserveAspectRatio="none">
        <path d="M0,20 C60,8 120,32 180,20 C240,8 300,32 360,20 C420,8 480,32 540,20 C600,8 660,32 720,20 C780,8 840,32 900,20 C960,8 1020,32 1080,20 C1140,8 1200,32 1260,20"
          fill="none" stroke="var(--ds-wave-line)" stroke-width="1" />
      </svg>
      <div class="charwave"></div>
    </div>
    <div class="layer under w4">
      <svg viewBox="0 0 1200 40" preserveAspectRatio="none">
        <path d="M0,20 C60,8 120,32 180,20 C240,8 300,32 360,20 C420,8 480,32 540,20 C600,8 660,32 720,20 C780,8 840,32 900,20 C960,8 1020,32 1080,20 C1140,8 1200,32 1260,20"
          fill="none" stroke="var(--ds-wave-line)" stroke-width="1" />
      </svg>
      <div class="charwave"></div>
    </div>
  </div>
</template>

<style scoped>
.ocean {
  position: fixed; inset: 0; z-index: 0; pointer-events: none; overflow: hidden;
  --sea-level: var(--ds-sea-level, 22%);
}

/* 海平面以上的天空，略提亮 */
.sky {
  position: absolute; left: 0; right: 0; top: 0;
  height: var(--sea-level);
  background: linear-gradient(180deg, var(--ds-wave-sky), transparent);
}

/* 一层波纹的通用样式 */
.layer {
  position: absolute; left: 0; width: 200%; height: 70px;
  animation: wave-slide linear infinite;
}
.ocean svg { width: 100%; height: 100%; }

.sea-surface {
  top: var(--sea-level); height: 40px;
  filter: drop-shadow(0 2px 8px var(--ds-wave-surface-glow));
  animation-duration: 11s;
}

.under { top: calc(var(--sea-level) + var(--dy)); opacity: var(--op); animation-duration: var(--sp); }
.under.w1 { --dy: 46px;  --op: .55; --sp: 16s; }
.under.w2 { --dy: 104px; --op: .34; --sp: 22s; animation-direction: reverse; }
.under.w3 { --dy: 176px; --op: .20; --sp: 30s; }
.under.w4 { --dy: 262px; --op: .11; --sp: 40s; animation-direction: reverse; }

@keyframes wave-slide { from { transform: translateX(0); } to { transform: translateX(-50%); } }

/* 文字波浪 */
.charwave {
  position: absolute; left: 0; top: 0; width: 200%; height: 100%;
  pointer-events: none;
}
.charwave :deep(span) {
  position: absolute;
  font-family: var(--ds-font-mono, monospace);
  white-space: nowrap; line-height: 1;
  font-weight: 700;
  color: var(--ds-wave-char);
  text-shadow: 0 0 6px var(--ds-wave-char-glow);
  will-change: transform, opacity;
}

@media (prefers-reduced-motion: reduce) {
  .layer { animation: none; }
}
</style>
