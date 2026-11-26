/**
 * 构造插件沙箱 iframe 的完整文档。
 *
 * 安全边界靠三件事共同成立，缺一不可：
 *   1. iframe 上的 `sandbox="allow-scripts"` —— **绝不加 `allow-same-origin`**。
 *      两者同时给等于没有沙箱：iframe 会拿到父页的 origin，进而能读写父页 DOM。
 *      只有 allow-scripts 时 iframe 处于 opaque origin，跨不过同源检查。
 *   2. 这里的 CSP `connect-src 'none'` —— 阻断插件把会话数据外发到自己的服务器。
 *   3. iframe 上的 `referrerpolicy="no-referrer"` —— 不泄露当前页面地址。
 *
 * 数据通过内联的 JSON 数据块注入而非 postMessage，避免 iframe 加载完成
 * 与数据到达之间的时序竞态。
 */

// 标签名拆开拼。这个文件里如果出现完整的脚本标签字面量，Vue SFC 的解析器
// 会把宿主 .vue 文件里的同名标签当成块的边界（历史上就是这么踩坑的）。
const TAG_OPEN = '<' + 'script'
const TAG_CLOSE = '<' + '/' + 'script' + '>'

/**
 * 把值序列化进内联数据块。必须转义 `<`：
 * 否则内容里出现的脚本结束标签会提前闭合数据块，后面的内容逃逸成可执行代码。
 */
export function inlineJson(value: unknown): string {
  return JSON.stringify(value ?? null).replace(/</g, '\\u003c')
}

/** 沙箱文档里允许插件使用的默认样式：透明背景 + 继承父页字体，尽量无感 */
const BASE_STYLE = `
  html, body { margin: 0; padding: 0; background: transparent; color: inherit; }
  /* 纵向永不滚：高度由父页按上报的 scrollHeight 定死，差一两个像素别再冒纵向滚动条。
     （overflow-y:hidden 会让 overflow-x 计算成 auto —— diff 长行的横向滚动保留。） */
  html, body { overflow-y: hidden; }
  body { font: 13px/1.5 ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif; }
  *, *::before, *::after { box-sizing: border-box; }
  pre, code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
`

const CSP =
  "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; " +
  "img-src data:; font-src data:; connect-src 'none'; form-action 'none'; base-uri 'none'"

/** iframe 内测量自身高度后回传的消息标记 */
export const SANDBOX_HEIGHT_MESSAGE = '__agentSandbox'

export function buildSandboxDoc(html: string, data?: unknown): string {
  // 注入给插件的数据挂在 window.__AGENT_DATA 上
  const dataBlock = `${TAG_OPEN} type="application/json" id="__agent_data">${inlineJson(data)}${TAG_CLOSE}`

  // 高度回传脚本：加载完成与后续任何尺寸变化都上报一次
  const reporter = `${TAG_OPEN}>
(function () {
  function report() {
    parent.postMessage(
      { ${SANDBOX_HEIGHT_MESSAGE}: true, height: document.documentElement.scrollHeight },
      '*',
    );
  }
  window.__AGENT_DATA = JSON.parse(
    document.getElementById('__agent_data').textContent || 'null',
  );
  window.addEventListener('load', report);
  if (window.ResizeObserver) new ResizeObserver(report).observe(document.documentElement);
})();
${TAG_CLOSE}`

  return `<!DOCTYPE html>
<html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${CSP}">
<style>${BASE_STYLE}</style>
</head><body>
${dataBlock}
${html}
${reporter}
</body></html>`
}
