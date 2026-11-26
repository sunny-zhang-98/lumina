# 外部插件协议 v1

本系统允许**外部工具把自己注册进来当工具用**。插件是一个独立部署的 HTTP 服务，
它主动向本系统报备自己；本系统把它的每个工具登记进工具注册表，供 LLM 调用。

协议底座是**自定义协议**（不是 MCP），只有两个方向、四个端点。

- 想先跑通再读规范：见 [`plugin-quickstart.md`](./plugin-quickstart.md)
- 机器可读定义：见 [`schema/v1/`](./schema/v1/)（存档）
- 可运行的完整示例：见 [`../python/examples/plugin-echo/`](../python/examples/plugin-echo/)

**本目录是自包含的。** 你不需要 Agent 系统的源码就能写插件 —— 所有必要的约定
都写在本文档和 `schema/` 里。schema 里的字段约束就是系统实际校验的约束，
照它们写不会错。如果实现与文档出现分歧，不是你写错了，是文档该更新了 ——
请反馈给系统维护者。

---

## 0. 给编写注册逻辑的 Agent：先读这一节

你要做的事是：**写一个 HTTP 服务，启动时调用本系统的注册接口报备自己的工具，
然后实现被调用时的执行接口。**

最短路径：

1. 复制 [`../python/agent_plugin.py`](../python/agent_plugin.py) —— 单文件、零依赖，
   里面已封装好鉴权头、超时、错误处理。
2. 照着 [`../python/examples/plugin-echo/echo_plugin.py`](../python/examples/plugin-echo/echo_plugin.py)
   写你的 `/invoke` 实现。
3. 启动时 `client.register(tools, base_url=...)`。

**必须满足的硬约束**（违反会被拒绝，见第 3、4 节）：

| 约束 | 规则 | 违反后果 |
|---|---|---|
| `plugin_id` | `^[a-z0-9][a-z0-9-]*$` —— **禁 `.`、禁 `_`、禁大写** | 整个注册 `400` |
| 不能占用 `fs` / `web` | 这两个是内置命名空间 | 整个注册 `400` |
| 工具 `name` | `^[a-zA-Z0-9_-]+$` —— **禁 `.`** | 该工具进 `rejected`，其余照常注册 |
| `protocol_version` | 必须等于 `"1"` | 整个注册 `400` |
| 注册请求 | 必须带 `Authorization: Bearer <PLUGIN_REGISTER_TOKEN>` | `401`（或未配置时 `503`） |
| `base_url` | 系统能访问到的地址，**不带尾斜杠** | 调用时连不上 |
| 业务失败 | 用 `200 + {"ok": false}`，**不要**用 4xx | 4xx 会被当成协议层故障，错误信息更含糊 |

**为什么 `plugin_id` 禁下划线**（这是最容易踩的坑，务必理解）：

本系统的工具在内部用点号命名（`gitlab.create_issue`），但发给 LLM API 时要转成
下划线（`gitlab_create_issue`），转换规则是 `replace('.', "_")`。若命名空间里允许
下划线，这个转换就不再是单射：

```
plugin_id = "x",   tool = "y_z"   →  x.y_z   →  x_y_z
plugin_id = "x_y", tool = "z"     →  x_y.z   →  x_y_z   ← 撞车
```

禁止命名空间含下划线后，API 名里的**第一个下划线必然是分隔符**，转换恢复单射，
也就不会出现「LLM 调用的名字对应到错误的工具」。系统在注册时会拒绝非法名，
但这个约束最好在插件侧就遵守。

**连字符不会被转换。** 转换规则只有「`.` → `_`」这一条，所以：

```
team-todo.add  →  team-todo_add     ← 连字符原样保留
gitlab.create_issue → gitlab_create_issue
```

连字符在发给 LLM 的工具名里是合法字符，不会报错，也不需要规避。
（写插件时你完全不用关心这个转换 —— 系统内部怎么叫、发给 LLM 叫什么，
对你的 `/invoke` 都没有影响：回调时 `tool` 字段永远是**局部名**。）

---

## 1. 协议概览

```
┌──────────────────────┐                    ┌──────────────────────┐
│   外部插件（你的服务） │                    │      本系统 (Agent)   │
└──────────────────────┘                    └──────────────────────┘
          │                                             │
          │  ① POST /api/plugins/register               │  启动/启动后随时
          │     （报备工具清单，幂等）                    │
          ├────────────────────────────────────────────►│
          │◄────────────────────────────────────────────┤
          │     200 {ok, registered[], rejected[]}      │
          │                                             │
          │  ② GET /api/plugins                         │  运维查询
          ├────────────────────────────────────────────►│
          │                                             │
          │  ③ POST /api/plugins/{id}/unregister        │  下线
          ├────────────────────────────────────────────►│
          │                                             │
          │  ④ POST {base_url}/invoke                   │  用户对话触发工具调用
          │◄────────────────────────────────────────────┤
          │─────►                                       │
          │     200 {ok:true, result, render?}          │
          │                                             │
```

**注册是 push 的**：插件主动报备，系统不会去扫描或发现插件。
**调用是系统发起的**：系统按注册时记下的 `base_url` 回调插件。

---

## 2. 系统侧端点（插件调用）

以下三个端点都需要鉴权头：

```
Authorization: Bearer <PLUGIN_REGISTER_TOKEN>
```

`PLUGIN_REGISTER_TOKEN` 是本系统启动时的环境变量。**若该变量未配置，这三个端点全部
返回 `503`**（默认关闭，而非默认开放）。

### 2.1 `POST /api/plugins/register` — 注册（幂等）

请求体见 [`schema/register-request.json`](./schema/v1/register-request.json)。

```json
{
  "protocol_version": "1",
  "plugin_id": "gitlab",
  "label": "GitLab 工具集",
  "version": "0.3.1",
  "base_url": "http://10.0.0.5:8081",
  "token": "插件自定义的令牌，系统回调时会带上",
  "timeout_ms": 30000,
  "tools": [
    {
      "name": "create_issue",
      "chinese_name": "创建 Issue",
      "description": "在指定项目下创建一个 Issue。",
      "parameters": {
        "type": "object",
        "properties": {
          "project": { "type": "string", "description": "项目路径，如 group/repo" },
          "title":   { "type": "string", "description": "标题" }
        },
        "required": ["project", "title"]
      },
      "view_html": "<div id=\"out\"></div>"
    }
  ]
}
```

字段说明：

| 字段 | 必填 | 说明 |
|---|---|---|
| `protocol_version` | ✅ | 固定 `"1"`。不等则整个注册失败 |
| `plugin_id` | ✅ | 命名空间。约束见第 0 节 |
| `label` | | 展示名，仅用于运维列表 |
| `version` | | 插件自身版本号，仅用于运维列表 |
| `base_url` | ✅ | 系统回调的基址。系统只是把它当**字符串前缀**，后面直接拼 `/invoke` 和 `/health` —— 见下方「关于 base_url 的拼接」 |
| `token` | | 系统回调时以 `Authorization: Bearer <token>` 带上。**省略或传 `null` 时，请求里根本不会有 `Authorization` 头**（不是带一个空的 `Bearer `）—— 插件应据此判断：没配 token 就没有这一层校验 |
| `timeout_ms` | | 单次调用超时，默认 `30000` |
| `tools` | ✅ | 工具清单，可为空数组（等于先占个坑） |
| `tools[].name` | ✅ | 局部名，系统会拼成 `<plugin_id>.<name>` |
| `tools[].chinese_name` | | 展示名，缺省用 `name` |
| `tools[].description` | ✅ | **发给 LLM 看的**，直接决定 LLM 会不会正确调用 |
| `tools[].parameters` | ✅ | 参数的 JSON Schema（`type: "object"`） |
| `tools[].view_html` | | 参数视图 HTML，见第 5 节 |

响应 `200`：

```json
{
  "ok": true,
  "plugin_id": "gitlab",
  "registered": ["gitlab.create_issue"],
  "rejected": [
    { "name": "gitlab.bad.name", "reason": "工具名非法：..." }
  ]
}
```

**幂等语义**：同一个 `plugin_id` 重复注册，会**先摘掉该插件此前的全部工具，再按新清单
重建**。因此插件删掉的工具会跟着消失，改了 `parameters` 等字段也会整体替换。
插件重启后无条件重新注册即可，不需要先 unregister。

单个工具注册失败**不会**让整个注册失败，它只会出现在 `rejected` 里。
`registered` 和 `rejected` 里都是**完整内部名**（带 `plugin_id.` 前缀）。

### 2.2 `POST /api/plugins/{plugin_id}/unregister` — 下线

无请求体。摘掉该插件的全部工具并删除记录。

```json
{ "ok": true, "plugin_id": "gitlab" }
```

### 2.3 `GET /api/plugins` — 列表

**不需要鉴权**（与其它 `/api/*` 一致），用于运维查看。

```json
{
  "plugins": [
    {
      "plugin_id": "gitlab",
      "label": "GitLab 工具集",
      "version": "0.3.1",
      "protocol_version": "1",
      "base_url": "http://10.0.0.5:8081",
      "status": "ok",
      "last_error": null,
      "tool_count": 3
    }
  ]
}
```

`status` 为 `ok` 或 `error`。**系统不做主动健康轮询** —— 插件是否活着，只有在真正
调用失败时才会体现为 `status: "error"` 与 `last_error` 有值。

> 注意：这里不返回 `token`，它是插件侧的秘密。

---

## 3. 插件侧端点（系统调用）

### 关于 `base_url` 的拼接（决定你服务端怎么路由）

系统**不对 `base_url` 做任何解析**，只是去掉尾斜杠后当字符串前缀，直接拼上
`/invoke`：

```rust
format!("{}/invoke", base_url.trim_end_matches('/'))
```

所以 `base_url` **可以带路径前缀**，插件完全可以把工具挂在子路径下：

| `base_url` | 系统实际请求的 URL |
|---|---|
| `http://10.0.0.5:8081` | `http://10.0.0.5:8081/invoke` |
| `http://10.0.0.5:8081/plugins/gitlab` | `http://10.0.0.5:8081/plugins/gitlab/invoke` |
| `https://gw.example.com/tools/gitlab/` | `https://gw.example.com/tools/gitlab/invoke`（尾斜杠被容忍） |

**这直接影响你的路由写法**：如果你的服务不是挂在根路径下，就不能硬编码
`path == "/invoke"`，而要按实际的挂载点匹配（或只匹配路径后缀）。
[`plugin-echo` 示例](../python/examples/plugin-echo/echo_plugin.py)就是挂在根路径下的
最简单情形。

`protocol_version` 在 URL 里没有位置，它只在请求体里 —— 所以同一个 `base_url`
只能对应一个协议主版本。

### 3.1 `POST {base_url}/invoke` — 执行工具

请求体见 [`schema/invoke-request.json`](./schema/v1/invoke-request.json)。

```json
{
  "protocol_version": "1",
  "tool": "create_issue",
  "input": { "project": "group/repo", "title": "修一个 bug" },
  "context": {
    "session_id": "0f1e...",
    "tool_use_id": "toolu_01...",
    "plugin_id": "gitlab"
  }
}
```

注意 `tool` 是**局部名**（`create_issue`），不是完整名（`gitlab.create_issue`）。

`context` 的三个字段**系统总是会带全**，不会是 `null` 或缺失。它们是给你做日志、
幂等、审计用的（比如用 `tool_use_id` 去重，防止重试导致重复执行）。你的 handler
可以完全不读它 —— 但既然一定拿得到，用它做幂等比什么都不做要好。

若注册时声明了非空 `token`，本请求会带上 `Authorization: Bearer <token>`，插件应校验；
未声明时**不带任何 `Authorization` 头**。

**成功响应**（HTTP `200`）：

```json
{
  "ok": true,
  "result": "已创建 issue #42",
  "render": { "kind": "view", "html": "<div>…</div>", "data": {}, "height": 200 }
}
```

- `result` 是**给 LLM 看的文本**，必填（可为空串）。它不会自动展示给用户，
  除非 `render` 缺席，前端才会把它当纯文本兜底展示。
- `render` 可选，用于富展示，见第 5 节。

**业务失败响应**（HTTP `200`，注意状态码仍是 200）：

```json
{
  "ok": false,
  "error": { "code": "UPSTREAM_4XX", "message": "权限不足，无法在 group/repo 创建 issue" }
}
```

`message` 会作为工具错误文本回到 LLM，LLM 可以据此调整参数重试 ——
**所以错误信息要写清楚、可操作**，不要只写「失败」。

**协议层失败**（鉴权不通过、请求体不合法、服务内部异常）才用 4xx/5xx。
系统会把响应体前 300 字符带进错误信息。

超时由注册时的 `timeout_ms` 控制，超时后系统放弃等待并报错。

### 3.2 `GET {base_url}/health` — 探活（可选）

实现即返回 2xx。系统目前**不会主动调用它**，保留给运维/负载均衡使用。

> **别和系统的 `/api/health` 搞混** —— 这是两个不同的端点，分属两侧：
>
> | 端点 | 归谁 | 作用 |
> |---|---|---|
> | `GET /api/health` | **Agent 系统** | 系统的健康检查，你在浏览器/curl 里探活用 |
> | `GET {base_url}/health` | **你的插件** | 你的服务自己的探活端点，**不带 `/api`** |

---

## 4. 命名约束与冲突

工具在系统内部的名字是 **`<plugin_id>.<name>`**，例如 `gitlab.create_issue`。

系统会校验：

- `plugin_id`：`^[a-z0-9][a-z0-9-]*$`，且不能是保留命名空间 `fs`、`web`
- `name`：`^[a-zA-Z0-9_-]+$`（允许下划线，**不允许点**）
- 转换出的 API 名（`gitlab_create_issue`）不得与已注册的其它工具冲突

`plugin_id` 非法或占用保留名 → 整个注册 `400`。
单个工具的 `name` 非法或 API 名冲突 → 该工具进 `rejected`，其余照常注册。

**会不会撞到内置工具？不会。** 工具名总是带 `<plugin_id>.` 前缀，而 `plugin_id`
不能是内置命名空间。系统内置工具只占这两个命名空间：

```
fs.*    文件与命令：read_file / write_file / edit_file / create_file /
                    delete_file / list_dir / glob / grep / read_many / run_command
web.*   网络：search
```

所以只要你的 `plugin_id` 不是 `fs` / `web`（注册时会直接拒绝），
你的工具名就**不可能**和内置工具撞名 —— 不必去猜内置清单、也不必刻意避开
`list`、`done` 这种常见词。真正可能冲突的只有**另一个插件**用了同一个 `plugin_id`，
或者恰好生成了一样的 API 名。

内部名与 API 名的对应关系对插件是**透明**的：插件只需要按完整名在 `/api/tools`
里找到自己的工具、把完整名加进角色的工具白名单即可（见第 7 节）。

---

## 5. 自定义视图（沙箱渲染）

插件可以提供两处自定义 HTML 视图，二者都是**不可信内容**，前端一律放进
`sandbox="allow-scripts"` 的 iframe 里渲染 —— 没有同源权限，拿不到父页的
DOM、Cookie、localStorage。

只有这两条通道，**没有第三条**。插件提供的 HTML 永远进不了主文档。

> 实现说明（**写插件时不需要关心**）：系统内部给自家内置工具留了一套
> `params_html` / `result_html` 模板机制，走的是同源 `v-html` 注入。那是一套
> **不对插件开放**的内部接口 —— 因为它的前提是「HTML 可信」，而插件提供的
> HTML 恰恰不可信。所以你在协议里找不到这两个字段，是对的，不是文档漏了。

### 5.1 参数视图：`tools[].view_html`

在 LLM 发起该工具调用、等待用户确认时展示。系统把该次调用的 `input`
（即 LLM 生成的参数）作为数据注入。

```html
<div class="row"><b>项目</b><span id="p"></span></div>
<div class="row"><b>标题</b><span id="t"></span></div>
<script>
  var d = window.__AGENT_DATA || {};
  document.getElementById('p').textContent = d.project || '';
  document.getElementById('t').textContent = d.title || '';
</script>
```

### 5.2 结果视图：`render` 字段

在工具执行完成、展示结果时使用。结构：

```json
{ "kind": "view", "html": "<div>…</div>", "data": { "any": "json" }, "height": 200 }
```

| 字段 | 必填 | 说明 |
|---|---|---|
| `kind` | ✅ | 目前只支持 `"view"` |
| `html` | ✅ | 完整或片段 HTML，在沙箱内渲染 |
| `data` | | 任意 JSON，注入为 `window.__AGENT_DATA` |
| `height` | | 初始高度（px），默认 120，范围会被限制在 40–1200 |

**无法识别的 `render` 会被忽略并降级**（后端打印一条告警），只损失富展示，
不影响工具结果本身。所以 `kind` 写错不会让工具调用失败。

### 5.3 沙箱内的可用能力

| 能力 | 是否可用 |
|---|---|
| 内联 `<style>` / `<script>` | ✅ |
| `data:` 的图片、字体 | ✅ |
| `window.__AGENT_DATA` 读注入数据 | ✅ |
| `parent.postMessage(...)` 上报高度 | ✅ |
| 访问父页 DOM | ❌（opaque origin，跨不过同源检查） |
| `fetch` / `XMLHttpRequest` / WebSocket | ❌（CSP `connect-src 'none'`） |
| 表单提交、`<base>` | ❌ |

沙箱内**没有可供复用的 class 名**，也没有 CSS 变量。宿主注入的只有这些基础样式：

```css
html, body { margin: 0; padding: 0; background: transparent; color: inherit; }
body { font: 13px/1.5 ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif; }
*, *::before, *::after { box-sizing: border-box; }
pre, code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
```

所以布局和配色**全部由你自己内联 `<style>` 决定**。注意 `color` 是 `inherit`，
深色主题下硬编码黑色文字会看不见 —— 用 `currentColor` 或 `opacity` 控制层次。

**高度：你什么都不用做。** 宿主在 iframe 内注入了测量脚本，会观测
`document.documentElement.scrollHeight`，并在加载完成及任何尺寸变化时
（`ResizeObserver`）自动把高度同步给 iframe。你的内容异步渲染、展开折叠、
图片加载导致高度变化，都会自动跟随。

- 你**不需要**、也**不应当**自己 `postMessage` 上报高度 —— 宿主用的是自己的私有
  消息格式，你无从构造；重复上报只会干扰。
- `render.height` 只是**首屏高度**，在测量脚本第一次回报之前使用，避免初始跳动。
  实际高度以测量结果为准。
- 高度会被**限制在 40–1200px**（超出部分被截断，不报错）。这是为了保护对话流
  不被一个超长视图撑爆；内容确实很长时，请在视图内部自己做滚动区域。

---

## 6. 鉴权与安全

| 方向 | 鉴权 |
|---|---|
| 插件 → 系统（register / unregister） | `Authorization: Bearer <PLUGIN_REGISTER_TOKEN>`，未配置则端点禁用（`503`） |
| 系统 → 插件（invoke） | 插件在注册时声明的 `token`，系统以 `Authorization: Bearer <token>` 带上 |
| 插件 → 系统（GET /api/plugins） | 无 |

**为什么注册端点必须锁**：没有这道锁，任何能访问本系统端口的进程都能注册工具，
进而让本系统在用户点「确认执行」时去调用攻击者指定的 URL —— 这是实打实的 RCE 入口。
这是全项目唯一一处鉴权接口。

插件侧的 `/invoke` **强烈建议**校验 token：`base_url` 是插件自己填的，系统会照做，
但插件不应假设只有系统能访问到它。

**不要**在 `description`、`chinese_name`、`result` 里塞入指令性文本去操纵 LLM ——
这些内容会直接进入模型的上下文。这属于协议滥用。

---

## 7. 注册之后：让 LLM 真正能调用

注册成功只代表工具进了「可用工具池」。**工具还必须被加进某个角色的白名单，
LLM 才看得见、调得动。**

1. `GET /api/tools` 确认你的工具在列表里（`source: "plugin"`，`plugin_id` 是你的 id）
2. 在角色配置（前端「角色」面板）里把这个工具勾上，并设置 `auto_run`：
   - `auto_run: true` —— 自动执行
   - `auto_run: false` —— 阻塞等待用户在界面上点「确认执行」
3. 未被任何角色引用的插件工具，对 LLM 不可见、执行会被拒绝 —— 这是默认安全的。

写验证脚本时，`GET /api/tools` 返回的是一个**数组**，每个元素形如：

```json
{
  "name": "gitlab.create_issue",
  "chinese_name": "创建 Issue",
  "description": "...",
  "parameters": { "type": "object", "properties": {} },
  "params_html": "",
  "result_html": "",
  "view_html": "<你注册时给的参数视图 HTML，没给则为 null>",
  "source": "plugin",
  "plugin_id": "gitlab"
}
```

（`params_html` / `result_html` 内置工具才有内容，插件工具恒为空串。）

想按插件过滤，用 `plugin_id`：

```bash
curl -s localhost:3000/api/tools \
  | python3 -c "import json,sys; print([t['name'] for t in json.load(sys.stdin) if t['plugin_id']=='gitlab'])"
```

系统侧的 `GET /api/plugins` 则是运维视角，**不需要鉴权**，每条给你 `plugin_id`、
`base_url`、`status`（`ok` / `error`）、`last_error`、`tool_count`。前端右上角的
「🔌 插件」按钮就是它的可视化。

---

## 8. 持久化与重启行为

插件清单会完整存进 `plugins` 表（`manifest` JSONB 列）。系统**重启时不回连插件**，
直接按存下来的清单重建工具注册表，因此启动不会被挂掉的插件阻塞。

插件此刻是否活着，要等真正调用时才暴露：调用失败会把该插件的 `status` 置为
`error` 并记录 `last_error`。**插件重启后应重新调用注册接口**，这会把状态复位为 `ok`。

---

## 9. 排错

| 现象 | 原因 |
|---|---|
| `503 服务端未配置 PLUGIN_REGISTER_TOKEN` | 系统侧没设这个环境变量，注册接口默认关闭 |
| `401 无效的令牌` | `Authorization` 头缺失或 `PLUGIN_REGISTER_TOKEN` 不匹配 |
| `400 plugin_id ... 非法` | 命名空间含 `.`、`_` 或大写字母 |
| `400 plugin_id ... 是内置命名空间` | 用了 `fs` 或 `web` |
| `400 协议版本不兼容` | `protocol_version` 不是 `"1"` |
| 工具出现在 `rejected` 里 | 局部名含点号，或 API 名与已有工具冲突 |
| 工具注册成功但 LLM 不会调 | 没加进角色白名单（见第 7 节） |
| `插件 \`x\` 请求失败: ...` | `base_url` 填错，或插件没在监听 |
| `插件 \`x\` 调用超时` | 执行超过 `timeout_ms`，调大它或优化插件 |
| `插件 \`x\` 的响应不是合法 JSON` | 响应体不是 JSON，或没设 `Content-Type: application/json` |
| 视图没渲染出来 | `render.kind` 不是 `"view"`，或 `view_html` 字段名写错 |
| 视图渲染了但空白 | 插件 HTML 里读数据用了别的变量名，应为 `window.__AGENT_DATA` |
| 视图里 fetch 失败 | 预期行为，CSP 禁止沙箱内发起网络请求 |
| 视图文字看不见 | 沙箱内 `color` 是 `inherit`，硬编码了深色文字 |
