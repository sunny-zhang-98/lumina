# 插件快速上手：5 分钟跑通一个插件

完整规范见 [`plugin-protocol-v2.md`](./plugin-protocol-v2.md)。这里只走最短路径。

下面的例子用 **JS/TS SDK**（`@agent/plugin-sdk`，已发布）。它是目前唯一封装好的
客户端 —— 连接、握手、`id` 配对、掉线重连都由它负责，你只写回调。
**别的语言**（含 Python，见文末）请看规范手写 WebSocket 客户端。

---

## 0. 准备：给系统设一个注册令牌

插件端点默认**关闭**，必须显式开启：

```bash
# 在系统侧（后端进程的环境里）
export PLUGIN_REGISTER_TOKEN="$(openssl rand -hex 24)"
```

没设这个变量时，`/api/plugin-ws` 的握手返回 `503`。这是故意的 ——
没有这道锁，任何能访问本端口的进程都能注册工具，让系统去执行任意代码。

系统重启后需要重新设置；想持久化就写进 `.env`。

确认系统在跑：

```bash
curl -s localhost:3000/api/health
# {"status":"ok"}
```

---

## 1. 跑起来现成的示例插件

[`../js/example/editor-plugin.ts`](../js/example/editor-plugin.ts) 是一个最小插件，
同时演示了一个**工具**（`insert_text`，模型主动调）和一个**状态**（`cursor`，
系统每轮自动取）—— 这两者的区别就是 v2 的核心。

```bash
cd plugin/js && pnpm install && pnpm build

export AGENT_PLUGIN_TOKEN="刚才那个值"
node --experimental-strip-types example/editor-plugin.ts
```

它连的默认地址是 `ws://127.0.0.1:3000/api/plugin-ws`（可用 `AGENT_PLUGIN_URL` 覆盖）。

验证一下系统确实收到了：

```bash
curl -s localhost:3000/api/plugins | python3 -m json.tool
curl -s localhost:3000/api/tools | python3 -c "import json,sys;print([t['name'] for t in json.load(sys.stdin)])"
```

> **一个端点是全部。** 系统没有「插件要能被访问到」这个要求了 —— 连接是插件主动
> 连出去的。所以插件在 NAT 后面、在内网、甚至跑在浏览器里都能工作，
> 不需要任何回调地址或防火墙开口。

---

## 2. 让 LLM 真正能调用它

注册成功只是进了「可用工具池」。还要加进角色白名单：

1. 打开前端 → 「角色」面板 → 编辑某个角色
2. 在工具列表里找到 `editor.insert_text`（来源标为 plugin 的就是）
3. 勾上，并决定 `auto_run`：
   - 勾了自动执行 → 直接跑
   - 没勾 → 每次调用都会在对话里弹出「✅ 确认执行 / 🚫 拒绝」等你点
4. 用这个角色开一段对话，让它「调用 insert_text 工具，插入 hello」

**状态走的是另一条路**：同一个面板里勾选 `cursor`，它的值就会被拼进每轮请求的
上下文，模型无需调用就能看到 —— 但它**不会**进对话历史。

---

## 3. 写你自己的插件

```bash
pnpm add @agent/plugin-sdk
```

最小骨架：

```ts
import { definePlugin, ToolError } from '@agent/plugin-sdk'

const plugin = definePlugin({
  id: 'demo',              // ^[a-z0-9][a-z0-9-]*$，只能小写字母/数字/连字符，禁 `.` 禁 `_`
  label: '演示插件',
  version: '0.1.0',

  tools: {
    echo: {                // 键就是局部名，只能是字母/数字/下划线/连字符，禁 `.`
      chineseName: '回声',
      group: '演示.文本',   // 面板分组，纯展示 —— 见下
      description: '把输入原样返回。当用户想测试插件连通性时使用。',
      parameters: {
        type: 'object',
        properties: { text: { type: 'string', description: '要回显的文本' } },
        required: ['text'],
      },
      async run({ text }) {
        if (!text) throw new ToolError('缺少参数 text', 'BAD_INPUT')
        return `你说的是：${text}`
      },
    },
  },

  states: {
    uptime: {              // 状态：模型不调，系统每轮自动取
      chineseName: '运行时长',
      description: '本插件已运行的秒数。',
      schema: { type: 'number' },
      get: () => Math.floor(process.uptime()),
    },
  },
})

const token = process.env.AGENT_PLUGIN_TOKEN
if (!token) throw new Error('缺少 AGENT_PLUGIN_TOKEN')
plugin.connect({ url: 'ws://127.0.0.1:3000/api/plugin-ws', token })
```

改写要点，按重要性排序：

1. **`description` 是写给 LLM 看的**，直接决定模型会不会在对的时机调用它。
   写清楚「什么时候该用」，而不只是「它做什么」。
2. **失败用 `throw new ToolError(msg, code)`**，`message` 会被原样放进模型的上下文
   并据此重试。所以写「当前文件是只读的，无法插入」，而不是
   `EACCES: permission denied, open '/a.ts'` —— 前者模型能换个做法，后者只能让它困惑。
   内部异常（`throw new Error`）会变成 `PLUGIN_INTERNAL`，也兜得住，但信息没用。
3. **`parameters` 是标准 JSON Schema**，每个字段都要写 `description`。
4. **命名**：`id` 禁下划线（原因见规范第 0 节），工具 `name` / 状态 `key` 禁点号。
   这两个在 `definePlugin` 那一刻就会抛 —— 名字里带个点这种错不该等到服务端拒绝。

### `group` 只是分组，不是命名空间

它和局部名里的点号**看起来**像，作用却相反：

- **不进工具名。** 工具的身份永远是 `<你的 id>.<局部名>`，与 `group` 无关。
- **不进发给模型的请求。** 模型看到的是下划线形式（`demo_echo`）。
- **不影响用户存的白名单。** 用户在角色里勾选存的是完整工具名，所以**以后重新分组
  不必改名**，白名单不会因为整理分组而失效。这正是它单独成一个字段的全部理由。

面板取**第一段**作标题（上例是「演示」），不写就回落到的 `id`。按 `.` 分段，
**可以用中文**。校验只防爆：每段非空、无控制字符、总长 ≤ 64 —— 写错了会**整条工具被拒**。

---

## 4. 常见坑

| 现象 | 原因 |
|---|---|
| `503` | 忘了设 `PLUGIN_REGISTER_TOKEN` |
| `401` | 插件侧读到的 token 与系统不一致 |
| 连不上、一直重连 | 地址/端口不对，或系统没起。**SDK 分不出这三种情况**，只能看日志 |
| `close 4400` | `protocol_version` 不符，或消息不合法 |
| `close 4409` | `(plugin_id, instance_id)` 被另一条连接顶替 —— SDK 会换 `instance_id` 自动重连 |
| 工具在 `rejected` 里 | 工具名/状态 key 含点号、与已有工具撞名、或 `group` 非法 |
| 状态取值为「不可用」 | `get()` 超时了 —— 超时是 **500ms**，别在里面做 I/O |
| 注册成功但 LLM 不调用 | 没加进角色白名单（第 2 步） |

---

## 5. 下一步

- 完整的字段语义、错误语义、沙箱视图契约 → [`plugin-protocol-v2.md`](./plugin-protocol-v2.md)
- 校验你的消息是否符合协议 → [`schema/v2/messages.json`](./schema/v2/messages.json)
- SDK 的完整 API（实例模型、重连策略、`pushState`、事件）→ [`../js/README.md`](../js/README.md)
- 带沙箱结果视图的完整例子 → [`../js/example/editor-plugin.ts`](../js/example/editor-plugin.ts)
- 对着真服务端跑的协议回归测试 → [`../tests/smoke_ws.py`](../tests/smoke_ws.py)

> **用 Python 的话**，[`../python/README.md`](../python/README.md) 是同一套东西的
> Python 版（`pip install agent-plugin`，`@plugin.tool` / `@plugin.state` 装饰器），
> 走的路和上面完全一样。例子见 [`../python/examples/plugin-echo/`](../python/examples/plugin-echo/)。
