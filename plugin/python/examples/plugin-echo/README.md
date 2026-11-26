# 示例插件：echo

一个可直接运行的最小插件，用来验证整条链路，也是写自己插件时的起点。

提供两个工具和一个状态：

| 名字 | 类型 | 作用 |
|---|---|---|
| `echo.echo` | 工具 | 原样返回输入，带**参数视图**（用户确认时展示将要传什么） |
| `echo.reverse` | 工具 | 反转字符串，带**结果视图**（沙箱 iframe 里渲染） |
| `echo.uptime` | 状态 | 进程已运行的秒数，每轮自动注入上下文 |

两个工具都把**沙箱视图**用上了，可以拿来当参考实现 —— 一个在参数侧，一个在结果侧。

---

## 跑起来

**先给 Agent 系统开插件接入**（系统侧的环境变量，没设的话握手会返回 `503`）：

```bash
export PLUGIN_REGISTER_TOKEN="$(openssl rand -hex 24)"
```

再起插件。它需要知道**连哪儿**和**用什么令牌**：

```bash
export AGENT_PLUGIN_TOKEN="上面那个值"                    # 与系统侧一致，否则 401
export AGENT_PLUGIN_URL="ws://localhost:3000/api/plugin-ws"  # 缺省就是这个

pip install agent-plugin      # 或者在本目录的上一级：pip install -e .
python3 echo_plugin.py
```

预期输出：

```
INFO 已注册 3 项，被拒 0 项
✅ 已注册 3 项
   - echo.echo
   - echo.reverse
   - echo.uptime
```

> 注意**方向反了**：v2 里插件**主动连出去**，所以没有 `PLUGIN_BASE_URL` 这种
>「系统要能访问到你」的配置了。插件在 NAT 后面、在容器里、在另一台机器上都能工作，
> 不需要开放任何入站端口。

验证系统确实收到了：

```bash
curl -s localhost:3000/api/plugins | python3 -m json.tool
curl -s localhost:3000/api/tools | python3 -c "
import json,sys
print([t['name'] for t in json.load(sys.stdin) if t['source']=='plugin'])"
```

---

## 让 LLM 真正能调用它

注册成功只是进了「可用工具池」。还要加进角色白名单：

1. 打开前端 → 「角色」面板 → 编辑某个角色
2. 在工具列表里找到 `echo.echo`、`echo.reverse`（来源标为 plugin 的就是）
3. 勾上，并决定要不要自动执行：
   - 勾了自动执行 → 直接跑
   - 没勾 → 每次调用都会在对话里弹出「✅ 确认执行 / 🚫 拒绝」等你点
4. 用这个角色开一段对话，让它「调用 echo 工具，输入 hello」

**状态走的是另一条路**：同一个面板里勾上 `echo.uptime`，它的值就会被拼进每轮请求的
上下文，模型无需调用就能看到 —— 但它**不会**进对话历史，也不占工具调用轮次。

---

## 改写成你自己的插件

整个插件就是一个 `Plugin` 加几个装饰器。要点按重要性排：

1. **工具的 `description` 是写给模型看的**，直接决定它会不会在对的时机调用。
   写清楚「什么时候该用」，而不只是「它做什么」。
2. **失败抛 `ToolError(message, code)`**，`message` 会原样进模型的上下文。
   写「当前文件是只读的，无法插入」，别写 `EACCES: permission denied` ——
   前者模型能换个做法，后者只能让它困惑。
3. **`parameters` 是标准 JSON Schema**，每个属性都写 `description`。
4. **命名**：`id` 只能小写字母/数字/连字符（禁 `.` 禁 `_`），
   工具名和状态 key 禁点号。写错了在装饰器那一刻就抛，不会等到服务端拒。

---

## 常见坑

| 现象 | 原因 |
|---|---|
| `503` | 系统侧没设 `PLUGIN_REGISTER_TOKEN`，插件接入是关着的 |
| `401` | `AGENT_PLUGIN_TOKEN` 和系统侧的值不一致 |
| 一直重连、没别的输出 | 地址填错了，或系统没起。**这三种情况 SDK 分不出来**，只能看日志 |
| 工具出现在对话里但模型不调 | 没加进角色白名单（见上一节） |
| 日志迟迟不出现 | `print` 默认块缓冲。长驻进程里加 `flush=True` |
