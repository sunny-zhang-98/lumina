# `@agent/plugin-sdk`

用 JS/TS 给 agent 写外部插件。**你只写回调，不碰 WebSocket。**

连接、握手、`register` 报备、`id` 配对、掉线重连、`state.update` 节流全由 SDK 负责。

```sh
pnpm add @agent/plugin-sdk
```

> 装的是 Nexus 上的 `npm-group`。若拉不到，见文末「发布」。

---

## 快速上手

```ts
import { definePlugin, ToolError } from '@agent/plugin-sdk'

const plugin = definePlugin({
  id: 'editor',            // ^[a-z0-9][a-z0-9-]*$，不能是 fs / web
  label: 'a.ts',           // 展示名，运行时可改
  version: '0.1.0',

  tools: {
    insert_text: {
      chineseName: '插入文本',
      group: '文本编辑.插入',
      description: '在当前光标处插入文本。只在用户明确要求改文件时使用。',
      parameters: {
        type: 'object',
        properties: { text: { type: 'string' } },
        required: ['text'],
      },
      async run({ text }, ctx) {
        if (readOnly) throw new ToolError('当前文件是只读的，无法插入', 'READONLY')
        return `已在第 ${line} 行插入`
      },
    },
  },

  states: {
    cursor: {
      chineseName: '光标位置',
      description: '当前光标所在的行列。插入内容前应当先确认它。',
      schema: { type: 'object' },
      get: () => ({ line: 42, col: 8 }),
    },
  },
})

plugin.connect({ url: 'ws://localhost:3000/api/plugin-ws', token: TOKEN })
```

完整可运行的例子见 [`example/editor-plugin.ts`](example/editor-plugin.ts)。

---

## 工具 与 状态：两种东西

这是 v2 的核心区别，也是用错 SDK 最容易搞混的地方。

| | 工具（`tools`） | 状态（`states`） |
|---|---|---|
| 谁发起 | **模型**主动调 | **系统**每轮自动取 |
| 回调 | `run(args, ctx)` | `get()` |
| 什么时候 | 模型觉得该用时 | 每一轮 LLM 调用前 |
| 结果去哪 | 作为工具结果进对话 | 拼进 system 的**环境状态**块 |
| 该放什么 | 会**改变**世界的东西 | 只**观察**、描述当前情况的东西 |

一句话：**工具是模型伸手去够，状态是我们递到它眼前。**

一个「读光标位置」的动作应该是**状态**而不是工具 —— 做成工具的话，模型得先想起来调它，
而且每调一次就烧一轮往返；做成状态，它每轮自动就在上下文里。反过来，「插入文本」
必须是工具，因为只有模型知道该插什么。

---

## API

### `definePlugin(config)`

| 字段 | 必填 | 说明 |
|---|---|---|
| `id` | ✅ | 插件类型标识。同一 `id` 的多个实例共享同一份工具/状态声明 |
| `label` | | 展示名，运行时可改（`setLabel`） |
| `version` | | 自报版本，只做展示 |
| `tools` | | 对象，**键就是局部名** |
| `states` | | 同上 |

`id` 与工具/状态的局部名在**定义时**就校验 —— 名字里带个点这种错应该在
`definePlugin` 那一刻炸掉，而不是等 `register` 被服务端拒。

`tools` 里每个工具的字段：

| 字段 | 必填 | 说明 |
|---|---|---|
| `description` | ✅ | **给模型看的**，直接决定它会不会调、调得对不对 |
| `parameters` | | 参数 JSON Schema |
| `chineseName` | | 面板上的展示名，缺省用局部名 |
| `group` | | 面板分组，形如 `'文本编辑.插入'`。见下 |
| `viewHtml` | | 参数视图 HTML 模板，在沙箱 iframe 里渲染 |
| `run` | ✅ | 回调，见下一节 |

#### `group` 只是分组，不是命名空间

它和局部名里的点号**看起来**像，作用却相反：

- **不进工具名。** 工具的身份永远是 `<你的 id>.<局部名>`，与 `group` 无关。
- **不进发给模型的请求。** 模型看到的是下划线形式（`editor_insert_text`）。
- **不影响用户存的白名单。** 用户在角色里勾选工具存的是完整工具名，所以
  **以后重新分组不必改名**，白名单不会因为整理分组而失效。这正是它单独成一个
  字段、而不是编码进局部名的全部理由。

面板取**第一段**作标题，不写就回落到你的 `id`。按 `.` 分段，**可以用中文**——
它不进任何标识符位置。校验只防爆：每段非空、无控制字符、总长 ≤64 字符。
写错了会**整条工具被拒**（出现在 `register` 应答的 `rejected` 里），
而不是悄悄丢掉这个字段。

### 工具的 `run(args, ctx)`

返回值：

```ts
return '一句话'                                   // 成功，文本给模型
return { result: '…', render: { kind: 'view', html: '…' } }  // 带富视图（沙箱渲染）
return null                                       // 做完了，没什么可说的
throw new ToolError('文件是只读的', 'READONLY')     // 业务失败
throw new Error('…')                              // 会变成 PLUGIN_INTERNAL
```

**`ToolError` 的 `message` 会被原样放进模型的上下文。** 所以写「当前文件是只读的，
无法插入」，而不是 `EACCES: permission denied, open '/a.ts'` —— 前者模型能据此
换个做法，后者只能让它困惑。

`ctx`：

```ts
{ sessionId, toolUseId, pluginId, instanceId }
```

`toolUseId` 是 Anthropic 的工具调用 id，**可以当幂等键用**（重试时是同一个值）。

### 状态的 `get()`

同步或异步都行。**要快** —— 系统给 `state.get` 的超时是 500ms，而且每轮对话都会调。
读内存里的变量，别在这做 I/O。

返回 `undefined` = 「此刻没有值」，系统会把它标成 `不可用`（而不是当错误）。
单个 key 抛异常也只影响那一个 key，不会让整组状态变成不可用。

### `plugin.connect({ url, token, ... })`

| 选项 | 说明 |
|---|---|
| `url` | `ws://host/api/plugin-ws` |
| `token` | 服务端的 `PLUGIN_REGISTER_TOKEN` |
| `reconnect` | 关掉自动重连（默认开） |
| `socketFactory` | 注入 WebSocket 实现 |
| `backoffBaseMs` / `backoffMaxMs` | 退避参数（默认 1s 起、封顶 30s） |

### 其他

- `plugin.pushState({ cursor: 42 })` —— 主动推状态快照。推 `null` 表示删掉该 key。
  多次调用会合并，最多每 100ms 发一次。**不推也能工作**：系统优先 `get()` 现取，
  推上来的只是兜底。
- `plugin.setLabel('b.ts')` —— 改展示名。`instance_id` 不变，绑定和勾选都不受影响。
- `await plugin.disconnect()` —— 发 `bye` 后干净下线，不再重连。
- `plugin.on('registered' | 'status' | 'error' | 'invoked', cb)` —— 事件。

---

## 实例（instance）

同一个插件可以同时有多个实例 —— 两个编辑器标签页、两路视频流。每个标签页
**自动获得一个稳定的 `instance_id`**（存在 `sessionStorage` 里），刷新页面接回同一个实例。

你不需要做任何事。有两个细节值得知道：

**为什么是 `sessionStorage`。** 它是 per-tab 的。用 `localStorage` 的话两个标签页会
读到同一个 id，互相把对方顶下线。

**复制标签页。** 复制会把 `sessionStorage` 一起复制，于是两个标签页同 id，会互相顶
（关闭码 `4409`）。SDK 的处理是**换一个新的 `instance_id` 重连**，两边各自成为独立的
实例 —— 对编辑器来说正是想要的：两个标签页本来就是两个编辑器。

---

## 出错时会怎样

| 情况 | 行为 |
|---|---|
| 令牌不对 / 服务端没开插件端点 / 服务端不可达 | 退避重试，每次通过 `error` 事件报告（三种情况在浏览器里长得一模一样，分不出来） |
| 协议版本不符、插件名非法 | 报错并**停止重连** —— 重连不会让配置变对 |
| 收到 `4409`（被顶替） | 换 `instance_id` 立即重连 |
| 网络抖动断开 | 指数退避重连（1s 起，封顶 30s，带抖动） |

每次重连成功后都会重新 `hello` + `register` —— 服务端的清单是跟着连接生死走的，
不重新报备等于插件静默消失。

---

## 开发

```sh
pnpm install
pnpm typecheck
pnpm build          # 出 dist/：ESM + CJS + .d.ts
```

端到端测试（需要 agent 跑在 3100、假 LLM 跑在 9099）：

```sh
pnpm build && node test/e2e.mjs
```

它对着真服务端验证：握手、注册、工具调用往返、状态注入进 system 块、
被顶替后的换 id 重连、令牌错误的报错、主动下线的干净退出。

## 发布

**hosted `npm` 仓库**是发布目标（不是装包用的 `npm-group`，那里是只读聚合）：

```sh
pnpm publish --no-git-checks --registry http://nexus.zhunny.com/repository/npm/
```

> **`--registry` 里的 host 必须和 `~/.npmrc` 里那行 authToken 的字面地址完全一致。**
> npm 按 **URL 字符串**匹配 token，不做解析 —— `localhost:8081` 和 `nexus.zhunny.com`
> 即使指向同一台机器也不算匹配，表现是 `ENEEDAUTH`（而不是 401）。
>
> 所以上面写的是 `nexus.zhunny.com`，与 authToken 那行的 host 对齐。

**同版本号不能重复发布** —— 要再发必须先改 `package.json` 的 `version`：

```sh
pnpm version patch --no-git-tag-version   # 0.2.0 → 0.2.1
```

`pnpm publish` 会自动跑 `prepublishOnly`（`typecheck` + `build`），所以不用手工 build。

发布成功**不要只看 `pnpm publish` 的输出** —— 要从 `npm-group` 真装一次验证：
元数据里出现新版本号、tarball 能下、`shasum` 对得上，才算发出去了。

另外 `~/.npmrc` 里可能配了 `https-proxy` 而没有 `noproxy`；我们发的是 http，
正常不走代理，若卡住就给 npm 加上绕开代理的开关。
