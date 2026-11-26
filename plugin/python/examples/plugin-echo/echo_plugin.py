#!/usr/bin/env python3
"""一个完整可跑的最小插件：echo（回声）与 reverse（反转），外加一个 uptime 状态。

同时也是这个 SDK 的活文档 —— 它刻意把三种东西并排放：

  * 工具 `echo`      —— 模型主动调，带**参数视图**（用户确认时展示将要传什么）
  * 工具 `reverse`   —— 模型主动调，带**结果视图**（沙箱 iframe 里渲染）
  * 状态 `uptime`    —— 模型不调，系统每轮自动取回来注入上下文

工具与状态的这个区别就是整个 v2 的核心：**工具是模型伸手去够，状态是我们递到它眼前。**

跑起来：

    export AGENT_PLUGIN_TOKEN="…"          # 系统侧 PLUGIN_REGISTER_TOKEN 的同一个值
    python3 echo_plugin.py

    # 系统不在本机时：
    # export AGENT_PLUGIN_URL="ws://10.0.0.5:3000/api/plugin-ws"
"""

import os
import time

from agent_plugin import Plugin, ToolError, ok

STARTED_AT = time.time()

plugin = Plugin(
    id="echo",
    label="回声插件",
    version="0.1.0",
    # url= / token= 缺省时读 AGENT_PLUGIN_URL / AGENT_PLUGIN_TOKEN
)

# 参数视图：用户在对话里点「确认执行」时，这段 HTML 会在沙箱 iframe 内渲染，
# 让他看清**将要传什么**。数据经 window.__AGENT_DATA 注入，所以在模板里写个
# 占位节点，再用一小段脚本填进去。
#
# 沙箱内连不了网（CSP connect-src 'none'），也不能碰主文档 —— 只当它是一张
# 静态卡片来做。不写这个字段的话，前端会回退到通用的 JSON 展示。
ECHO_PARAMS_VIEW = """
<div style="font:13px ui-monospace,monospace;padding:8px">
  <div style="opacity:.6;margin-bottom:4px">将要回显</div>
  <div id="t" style="font-weight:600"></div>
</div>
<script>
  document.getElementById('t').textContent = (window.__AGENT_DATA || {}).text || '（空）';
</script>
"""


@plugin.tool(
    "echo",
    chinese_name="回声",
    group="演示.文本",
    description="把输入原样返回。当用户想验证插件连通性，或需要回显一段文本时使用。",
    parameters={
        "type": "object",
        "properties": {
            "text": {"type": "string", "description": "要回显的文本"},
        },
        "required": ["text"],
    },
    view_html=ECHO_PARAMS_VIEW,
)
def echo(input, ctx):
    """最简单的工具：一个参数，一句返回值。

    `description` 是**给模型看的**（写在装饰器里），`ctx` 里的 tool_use_id
    可以当幂等键用 —— 系统重试时是同一个值。
    """
    text = input.get("text", "")
    if not text:
        # 业务失败**抛 ToolError**，不要让它变成未捕获的异常。
        # message 会被原样交给模型，所以要写清楚、可操作。
        raise ToolError("缺少参数 text，请提供要回显的文本", "BAD_INPUT")
    return f"回显：{text}"


@plugin.tool(
    "reverse",
    chinese_name="反转字符串",
    group="演示.文本",
    description="把字符串倒过来。用户想玩文字游戏或需要反转一段文本时使用。",
    parameters={
        "type": "object",
        "properties": {
            "text": {"type": "string", "description": "要反转的文本"},
        },
        "required": ["text"],
    },
)
def reverse(input, ctx):
    """带**结果视图**的工具：返回值不是一句文本，而是一张卡片。

    结果视图同样在沙箱里渲染，数据来自 render.data。
    """
    text = input.get("text", "")
    if not text:
        raise ToolError("缺少参数 text", "BAD_INPUT")
    flipped = text[::-1]
    return ok(
        f"反转结果：{flipped}",
        render={
            "kind": "view",
            "html": (
                "<div style='font:13px ui-monospace,monospace;padding:8px'>"
                "<div style='opacity:.6'>原文 → 反转</div>"
                "<div id='r' style='font-weight:600;margin-top:4px'></div></div>"
                "<scr" + "ipt>"
                "document.getElementById('r').textContent ="
                " ((window.__AGENT_DATA||{}).from||'') + ' → ' +"
                " ((window.__AGENT_DATA||{}).to||'');"
                "</scr" + "ipt>"
            ),
            "data": {"from": text, "to": flipped},
            "height": 60,
        },
    )


@plugin.state(
    "uptime",
    chinese_name="运行时长",
    description="本插件进程已运行的秒数。用户问「插件跑了多久」时用它，不必调用任何工具。",
    schema={"type": "number"},
)
def uptime():
    """状态取值**要快** —— 系统给的超时是 500ms，而且每轮对话都会调。

    这里读的是内存里的常量，所以没问题。返回 None 表示「此刻没有值」，
    系统会把它标成「不可用」而不是当错误。
    """
    return round(time.time() - STARTED_AT, 1)


# print 默认是块缓冲的 —— 插件是个长驻进程，输出被缓冲住的话，
# 日志要等到缓冲满才出现，调试时看起来就像「什么都没发生」。
# 用 flush=True 让它立刻可见。
def on_registered(result):
    print(f"✅ 已注册 {len(result.get('registered', []))} 项", flush=True)
    for name in result.get("registered", []):
        print(f"   - {name}", flush=True)
    for item in result.get("rejected", []):
        print(f"   ✗ {item.get('name')}：{item.get('reason')}", flush=True)


def on_error(exc):
    print(f"⚠️  {type(exc).__name__}: {exc}", flush=True)


if __name__ == "__main__":
    # 不设的话 SDK 会在连不上时静默退避重连，看起来像「卡住了」——
    # 启动就明确报错更省事。
    if not os.environ.get("AGENT_PLUGIN_TOKEN"):
        raise SystemExit("❌ 请先设置 AGENT_PLUGIN_TOKEN（系统侧 PLUGIN_REGISTER_TOKEN 的同一个值）")

    plugin.on("registered", on_registered)
    plugin.on("error", on_error)
    plugin.run()
