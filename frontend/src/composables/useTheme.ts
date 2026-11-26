import { ref, watchEffect } from 'vue'

/**
 * 主题切换：'dark'（深海）/ 'light'（浅海）。
 *
 * 只做一件事 —— 把当前主题写到 `<html data-theme>` 上，让 tokens.css 里的
 * `[data-theme="light"]` 选中生效。组件不感知主题，全靠变量自动跟随。
 *
 * 取值优先级：localStorage 里用户显式选过的 > 系统偏好（prefers-color-scheme）。
 * 用户一旦手动切过，就记住并只认这个选择，不再跟系统走。
 */

export type Theme = 'dark' | 'light'

const STORAGE_KEY = 'ds-theme'

/** 读用户显式选择；没有则返回 null（交给系统偏好兜底）。 */
function storedTheme(): Theme | null {
  const v = localStorage.getItem(STORAGE_KEY)
  return v === 'dark' || v === 'light' ? v : null
}

function systemTheme(): Theme {
  return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark'
}

/** 当前主题。首次访问时若没存过，跟随系统。 */
const theme = ref<Theme>(storedTheme() ?? systemTheme())

// 主题 ��� DOM 属性。只在这里写 DOM，别处不碰。
watchEffect(() => {
  document.documentElement.dataset.theme = theme.value
})

// 用户没显式选过时，跟着系统变（用户选了就断开这段联动）。
window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => {
  if (storedTheme() === null) theme.value = systemTheme()
})

export function useTheme() {
  function toggle(): void {
    theme.value = theme.value === 'dark' ? 'light' : 'dark'
    localStorage.setItem(STORAGE_KEY, theme.value)
  }

  return { theme, toggle }
}
