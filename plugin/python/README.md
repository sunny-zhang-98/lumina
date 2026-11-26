# `agent-plugin`

用 Python 给 agent 写外部插件。**你只写回调，不碰 WebSocket。**

连接、`hello` 握手、`register` 报备、`id` 配对、掉线重连、被顶替后换实例，
全由这个库负责。

```sh
pip install agent-plugin
```

> 装的是 Nexus 上的 `pypi-group`。若拉不到，见文末「发布」。

---

## 快速上手

```python
import time

from agent_plugin import Plugin, ToolError

STARTED = time.time()
plugin = Plugin(id="demo", label="演示插件", version="0.1.0")


@plugin.tool(
    "echo",
    chinese_name="回声",
    group="演示.文本",
    description="把输入原样返回。用户想验证插件连通性时使用。",
    parameters={
        "type": "object",
        "properties": {"text": {"type": "string", "description": "要回显的文本"}},
        "required": ["text"],
    },
)
def echo(input, ctx):
    if not input.get("text"):
        raise ToolError("缺少参数 text", "BAD_INPUT")
    return f"你说的是：{input['text']}"


@plugin.state("uptime", chinese_name="运行时长",
              description="本插件已运行的秒数。", schema={"type": "number"})
def uptime():
    return round(time.time() - STARTED, 1)


if __name__ == "__main__":
    plugin.run()  # 读 AGENT_PLUGIN_URL / AGENT_PLUGIN_TOKEN
```

完整可运行的例子见 [`examples/plugin-echo/`](examples/plugin-echo/)。

---

## 工具 与 状态：两种东西

这是 v2 的核心区别，也是用错最容易翻车的地方。

| | 工具（`tools`） | 状态（`states`） |
|---|---|---|
| 谁发起 | **模型**主动调 | **系统**每轮自动取 |
| 装饰器 | `@plugin.tool` | `@plugin.state` |
| 回调 | `handler(input, ctx)` | `getter()` |
| 结果去哪 | 作为工具结果进对话 | 拼进 system 的**环境状态**块 |
| 该放什么 | 会**改变**世界的东西 | 只**观察**、描述当前情况的东西 |

一句话：**工具是模型伸手去够，状态是我们递到它眼前。**

「读光标位置」应该是**状态**而不是工具 —— 做成工具的话，模型得先想起来调它，
而且每调一次就烧一轮往返；做成状态，它每轮自动就在上下文里。
反过来「插入文本」必须是工具，因为只有模型知道该插什么。

---

## API

### `Plugin(id=..., *, label=..., version=..., url=..., token=...)`

| 字段 | 必填 | 说明 |
|---|---|---|
| `id` | ✅ | 插件类型标识。同一 `id` 的多个实例共享同一份工具/状态声明 |
| `label` | | 展示名，运行时可改（`set_label`） |
| `version` | | 自报版本，只做展示 |
| `url` | | 默认 `ws://127.0.0.1:3000/api/plugin-ws`，读 `AGENT_PLUGIN_URL`。填 `http://host:3000` 也会被接住 |
| `token` | | 服务端的 `PLUGIN_REGISTER_TOKEN`，读 `AGENT_PLUGIN_TOKEN` |

`id` 与工具/状态的名字在**声明时**就校验 —— 名字里带个点这种错应该在
`@plugin.tool` 那一刻炸掉，而不是等 `register` 被服务端拒。

### `@plugin.tool(name, *, description, parameters=None, chinese_name='', group='', view_html=None)`

| 参数 | 必填 | 说明 |
|---|---|---|
| `description` | ✅ | **给模型看的**，直接决定它会不会调、调得对不对 |
| `parameters` | | 参数 JSON Schema。字段名与协议一致 |
| `chinese_name` | | 面板上的展示名，缺省用局部名 |
| `group` | | 面板分组，形如 `'文本编辑.插入'`。见下 |
| `view_html` | | 参数视图 HTML 模板，在沙箱 iframe 里渲染 |

handler 的签名固定是 `handler(input, ctx)`，`ctx` 是 `ToolContext`。
**同步和异步都可以**（`async def` 也行）—— 同步的会被丢到线程里跑，
不会阻塞连接。

#### `group` 只是分组，不是命名空间

它和局部名里的点号**看起来**像，作用却相反：

- **不进工具名。** 工具的身份永远是 `<你的 id>.<局部名>`，与 `group` 无关。
- **不进发给模型的请求。** 模型看到的是下划线形式（`demo_echo`）。
- **不影响用户存的白名单。** 用户在角色里勾选存的是完整工具名，所以
  **以后重新分组不必改名**，白名单不会因为整理分组而失效。这正是它单独成一个
  字段、而不是编码进局部名的全部理由。

面板取**第一段**作标题，不写就回落到你的 `id`。按 `.` 分段，**可以用中文**。
校验只防爆：每段非空、无控制字符、总长 ≤ 64 字符。写错了在声明时就抛。

### handler 的返回值

```python
return '一句话'                                    # 成功，文本给模型
return ok('…', render={'kind': 'view', 'html': '…'})  # 带富视图（沙箱渲染）
return None                                        # 做完了，没什么可说的
raise ToolError('文件是只读的', 'READONLY')          # 业务失败
raise RuntimeError('…')                            # 会变成 PLUGIN_INTERNAL
```

**`ToolError` 的 `message` 会被原样放进模型的上下文。** 所以写「当前文件是只读的，
无法插入」，而不是 `EACCES: permission denied, open '/a.ts'` —— 前者模型能据此
换个做法，后者只能让它困惑。

`ctx` 里的东西：

```python
ctx.session_id    # 哪个会话触发的
ctx.tool_use_id   # 模型侧的工具调用 id，**可以当幂等键用**（重试时是同一个值）
ctx.plugin_id
ctx.instance_id
```

### `@plugin.state(key, *, description, schema=None, chinese_name='', view_html=None)`

getter 同步或异步都行。**要快** —— 系统给 `state.get` 的超时是 500ms，而且每轮对话
都会调。读内存里的变量，别在这做 I/O。

返回 `None` = 「此刻没有值」，系统会把它标成 `不可用`（而不是当错误）。
单个 key 抛异常也只影响那一个 key，不会让整组状态变成不可用。

### 其他

- `plugin.push_state({'cursor': 42})` —— 主动推状态快照。推 `None` 表示删掉该 key。
  多次调用会合并，最多每 100ms 发一次。**不推也能工作**：系统优先调 `getter()`
  现取，推上来的只在超时/离线时兜底。
- `plugin.set_label('b.ts')` —— 改展示名。`instance_id` 不变，绑定和勾选都不受影响。
- `await plugin.disconnect()` —— 发 `bye` 后干净下线，不再重连。
- `plugin.on('registered' | 'status' | 'error' | 'invoked', callback)` —— 事件。
- `await plugin.serve_forever()` —— `run()` 的 async 版本，用来嵌进已有的 event loop。

---

## 实例（instance）

同一个插件可以同时有多个实例 —— 两个编辑器标签页、两路视频流。
Python 侧通常是**一个进程一个实例**，`instance_id` 在进程启动时生成一次
（形如 `py-8f3a1c9d`），之后固定不变。需要的话可以用 `instance_id=` 或
`AGENT_PLUGIN_INSTANCE_ID` 指定。

**你不需要做任何事。** 有两个细节值得知道：

**为什么不用持久化。** 浏览器侧必须把 `instance_id` 存进 `sessionStorage`，否则每次
刷新都会多出一个实例。Python 没有「刷新」这回事 —— 进程重启就是一个新实例，
而旧连接的 TCP 一断系统立刻就知道，不会留下僵尸。

**被顶替会怎样。** 同一个 `(plugin_id, instance_id)` 同时只允许一条连接。
如果另一个进程拿了同样的 id 连上来，你会收到关闭码 `4409`，本库会**自动换一个
新 id 重连**，两边各自成为独立实例。

---

## 出错时会怎样

| 情况 | 行为 |
|---|---|
| 令牌不对（HTTP 401） | 报错并**停止重连** —— 换个令牌不会自己变对 |
| 服务端没开插件端点（503） | 同上 |
| 协议版本不符、名字非法（`4400`） | 同上 |
| 服务端不可达 / 网络抖动 | 指数退避重连（1s 起，封顶 30s，带 ±25% 抖动） |
| 收到 `4409`（被顶替） | 换 `instance_id` 立即重连 |

每次重连成功后都会重新 `hello` + `register` —— 服务端的清单是跟着连接生死走的，
不重新报备等于插件静默消失。

---

## 开发

```sh
pip install -e .        # 本地开发，不必每次上传
```

端到端测试（需要 agent 跑在 3100、假 LLM 跑在 9099）：

```sh
python3 ../tests/e2e_py_sdk.py 3100
```

它对着真服务端验证：握手、注册、工具调用往返、状态注入进 system 块、
被顶替后的换 id 重连、令牌错误的报错、主动下线的干净退出。

## 发布

```sh
python -m build
twine upload -r nexus dist/*
```

`~/.pypirc` 里的 `nexus` 指向 hosted 的 `pypi` 仓库。
装包侧零配置：`pip.conf` 的 index-url 指向 `pypi-group`（聚合了 hosted 与公共 PyPI），
传上去即可 `pip install agent-plugin`。

**同版本号不能重复发布** —— 要再发必须先改 `pyproject.toml` 的 `version`。
