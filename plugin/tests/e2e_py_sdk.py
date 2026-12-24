#!/usr/bin/env python3
"""`agent_plugin`（Python SDK）的端到端验证 —— 对着**真**的 agent 跑。

单测证明不了这个 SDK 有用：它的全部价值在于「和真服务端讲话讲得对不对」。
所以这里起一个真的插件连接，走真的握手、真的注册、真的工具调用。

是 `plugin/js/test/e2e.mjs` 的 Python 对等物 —— 两边断言的是同一批行为，
这样两个 SDK 不会悄悄长歪。

前置：
  1. agent 跑在 PORT（默认 2663），**cwd 必须是 /tmp/e2e**（providers.yaml 从 cwd 读）
  2. 假 LLM 跑在 9099（`/tmp/e2e/fake_llm.py`）—— 工具调用那一段需要它

    cd /tmp/e2e && PORT=2663 /path/to/agent/target/debug/agent &
    python3 plugin/tests/e2e_py_sdk.py 2663
"""

import asyncio
import json
import os
import re
import sys
import urllib.error
import urllib.request

# 优先用**已安装**的 agent_plugin（这样拿干净 venv 里的发布产物跑，就能验证
# 发布出去的那个包真的能用）；装不上才退回仓库里这份，方便改代码时直接跑。
try:
    import agent_plugin  # noqa: F401
except ImportError:
    sys.path.insert(
        0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "python")
    )

from agent_plugin import Plugin, ToolError  # noqa: E402

print(f"（用的 agent_plugin: {agent_plugin.__file__}）")

PORT = sys.argv[1] if len(sys.argv) > 1 else "2663"
BASE = f"http://127.0.0.1:{PORT}"
WS_URL = f"ws://127.0.0.1:{PORT}/api/plugin-ws"

E2E_DIR = "/tmp/e2e"
TOOL_MODE = f"{E2E_DIR}/tool_mode"
TOOL_NAME_FILE = f"{E2E_DIR}/tool_name"

# 刻意不用 editor —— 免得和别的测试互相顶掉实例
PLUGIN_ID = "pysdktest"
TOOL_LOCAL = "echo"
TOOL_API_NAME = f"{PLUGIN_ID}_{TOOL_LOCAL}"

FAILED = []


def check(name, cond, detail=""):
    print(f"  {'✅' if cond else '❌'} {name}{'' if cond else '  ← ' + str(detail)}")
    if not cond:
        FAILED.append(name)


def read_token():
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    with open(os.path.join(root, ".env")) as f:
        for line in f:
            if line.startswith("PLUGIN_REGISTER_TOKEN="):
                return line.split("=", 1)[1].strip()
    raise SystemExit("❌ .env 里没有 PLUGIN_REGISTER_TOKEN")


def http(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        BASE + path,
        data=data,
        method=method,
        headers={"Content-Type": "application/json"} if data else {},
    )
    with urllib.request.urlopen(req, timeout=10) as resp:
        raw = resp.read().decode()
    return json.loads(raw) if raw else {}


def get(path):
    return http("GET", path)


def send(path, body, method="POST"):
    return http(method, path, body)


async def wait_for(what, predicate, timeout=10.0):
    deadline = asyncio.get_event_loop().time() + timeout
    while asyncio.get_event_loop().time() < deadline:
        value = await predicate()
        if value:
            return value
        await asyncio.sleep(0.05)
    raise AssertionError(f"等不到：{what}（超时 {timeout}s）")


async def run_chat(session_id):
    """跑一次对话，返回收到的 SSE 事件名列表。"""
    # 消息必须走 POST body（流的 query 会撞上请求行上限），流只跑这一轮
    send("/api/chat/message", {"session_id": session_id, "message": "go"})
    url = (
        f"{BASE}/api/chat/stream?session_id={session_id}"
        f"&thinking_enabled=false"
    )
    events = []
    req = urllib.request.Request(url)
    loop = asyncio.get_event_loop()

    def read_all():
        with urllib.request.urlopen(req, timeout=60) as resp:
            return resp.read().decode("utf-8", "replace")

    raw = await loop.run_in_executor(None, read_all)
    for chunk in raw.split("\n\n"):
        for line in chunk.split("\n"):
            if line.startswith("event: "):
                events.append(line[7:].strip())
    return events


def first_sop():
    """取一份能加载的 SOP 来建会话（SOP 即流，会话绑它）。"""
    sops = [s for s in get("/api/sops") if s.get("ok")]
    assert sops, "没有可用的 SOP"
    return sops[0]


def sop_mode_and_hash(sop_name):
    """取这份 SOP 的默认模式 id + 当前指纹（PATCH 时要带）。"""
    d = get(f"/api/sops/{sop_name}")
    spec = d["spec"]
    mode_id = spec.get("default_mode")
    assert mode_id, f"SOP {sop_name} 没有 default_mode"
    return mode_id, d["fingerprint"]


def find_plugin(plugin_id):
    for p in get("/api/plugins").get("plugins", []):
        if p.get("plugin_id") == plugin_id:
            return p
    return None


class Tracked:
    """把 SDK 的事件收成一份可断言的状态。"""

    def __init__(self, plugin):
        self.plugin = plugin
        self.online = False
        self.registered = []
        self.errors = []
        self.invoked = []
        plugin.on("status", self._on_status)
        plugin.on("registered", self.registered.append)
        plugin.on("error", self.errors.append)
        plugin.on("invoked", lambda name, ctx, out, err: self.invoked.append((name, ctx, out, err)))

    def _on_status(self, status, reason=""):
        self.online = status == "online"


def make_plugin(token):
    p = Plugin(
        id=PLUGIN_ID,
        label="Python SDK 测试",
        version="0.1.0",
        url=WS_URL,
        token=token,
    )
    @p.tool(
        TOOL_LOCAL,
        chinese_name="回声",
        group="文本.回显",
        description="把输入原样返回。用户想验证插件连通性时使用。",
        parameters={
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "required": ["text"],
        },
    )
    def echo(input, ctx):
        if not input.get("text"):
            raise ToolError("缺少参数 text", "BAD_INPUT")
        return f"回显：{input['text']}"

    return p


async def raw_hello(instance_id, token):
    """用裸 WebSocket 假装「另一个标签页」—— 验证被顶替后的换 id 重连。"""
    import websockets

    ws = await websockets.connect(f"{WS_URL}?token={token}")
    await ws.send(
        json.dumps(
            {
                "id": "r-1",
                "method": "hello",
                "params": {
                    "protocol_version": "1",
                    "plugin_id": PLUGIN_ID,
                    "instance_id": instance_id,
                    "label": "冒牌连接",
                    "version": "0",
                },
            }
        )
    )
    for _ in range(20):
        frame = json.loads(await asyncio.wait_for(ws.recv(), timeout=5))
        if frame.get("id") != "r-1":
            continue
        if (frame.get("result") or {}).get("ok"):
            return ws
        raise AssertionError(f"冒牌连接被拒：{frame}")
    raise AssertionError("冒牌连接握手超时")


async def main():
    token = read_token()

    print("1. 连接 → hello → register")
    plugin = make_plugin(token)
    track = Tracked(plugin)
    task = asyncio.create_task(plugin.serve_forever())

    await wait_for("上线", lambda: asyncio.sleep(0, result=track.online))

    reg = track.registered[0]
    check("工具已注册", f"{PLUGIN_ID}.{TOOL_LOCAL}" in reg.get("registered", []), reg)
    check("没有被拒的条目", not reg.get("rejected"), reg.get("rejected"))
    check("SDK 认为已在线", track.online)

    listed = find_plugin(PLUGIN_ID)
    check("服务端看到插件在线", listed and listed.get("online") is True, listed)
    inst = (listed or {}).get("instances") or []
    check("服务端看到本实例 id", any(i.get("instance_id") == plugin.instance_id for i in inst), inst)
    check("实例 id 形状合法", bool(re.match(r"^[a-zA-Z0-9_-]{1,64}$", plugin.instance_id)), plugin.instance_id)

    print("3. 真的跑一轮对话：工具调用")
    sop = first_sop()
    sop_name = sop["name"]
    mode_id, fingerprint = sop_mode_and_hash(sop_name)
    original_auto_run = get(f"/api/sops/{sop_name}")["spec"]["modes"][mode_id].get("auto_run", {})
    session = send("/api/sessions", {"sop_name": sop_name})
    print("   session:", session["id"])

    with open(TOOL_NAME_FILE, "w") as f:
        f.write(TOOL_API_NAME)
    open(TOOL_MODE, "w").close()
    # 工具白名单现在住在 SOP 的工作模式里（`modes.<id>.auto_run`）
    patched = dict(original_auto_run)
    patched[f"{PLUGIN_ID}.{TOOL_LOCAL}"] = True
    send(
        f"/api/sops/{sop_name}/modes/{mode_id}",
        {"auto_run": patched, "expect_hash": fingerprint},
        "PATCH",
    )

    try:
        events = await run_chat(session["id"])
    finally:
        for f in (TOOL_MODE, TOOL_NAME_FILE):
            if os.path.exists(f):
                os.unlink(f)
        send(
            f"/api/sops/{sop_name}/modes/{mode_id}",
            {"auto_run": original_auto_run, "expect_hash": sop_mode_and_hash(sop_name)[1]},
            "PATCH",
        )

    check("出现 tool_call", "tool_call" in events, events)
    check("出现 tool_result", "tool_result" in events, events)
    check("对话正常结束", events and events[-1] == "done", events)

    check("SDK 的 handler 真的被调到了", len(track.invoked) == 1, track.invoked)
    if track.invoked:
        name, ctx, out, err = track.invoked[0]
        check("调用的是 echo", name == TOOL_LOCAL, name)
        check("ctx.session_id 正确", ctx.session_id == session["id"], ctx)
        check("ctx.instance_id 正确", ctx.instance_id == plugin.instance_id, ctx)
        check("ctx.plugin_id 正确", ctx.plugin_id == PLUGIN_ID, ctx)
        check("ctx.tool_use_id 非空", bool(ctx.tool_use_id), ctx)
        check("handler 没抛异常", err is None, err)
        check("返回值是回显文本", out == "回显：来自模型", out)

    print("4. 被同身份的连接顶替 → 换 instance_id 重连")
    old_instance = plugin.instance_id
    impostor = await raw_hello(old_instance, token)
    try:
        await wait_for(
            "SDK 用新 id 重新上线",
            lambda: asyncio.sleep(0, result=track.online and plugin.instance_id != old_instance),
        )
        check("换了新的 instance_id", plugin.instance_id != old_instance, {"旧": old_instance, "新": plugin.instance_id})
        check("重新注册成功（工具不会消失）", len(track.registered) >= 2, len(track.registered))

        relisted = find_plugin(PLUGIN_ID)
        ids = [i.get("instance_id") for i in (relisted or {}).get("instances") or []]
        check("服务端同时看到两个实例", len(ids) == 2, ids)
        check("新 id 在服务端列表里", plugin.instance_id in ids, ids)
    finally:
        await impostor.close()

    await wait_for(
        "冒牌连接下线",
        lambda: asyncio.sleep(0, result=len(((find_plugin(PLUGIN_ID) or {}).get("instances") or [])) == 1),
    )

    print("5. 令牌不对：要报错、不能假装在线")
    bad = Plugin(id=f"{PLUGIN_ID}bad", url=WS_URL, token="definitely-wrong", reconnect=False)
    bad_track = Tracked(bad)
    await asyncio.wait_for(bad.serve_forever(), timeout=10)
    check("报了错", bool(bad_track.errors), "一个错都没报")
    check("没有假装在线", not bad_track.online)
    if bad_track.errors:
        check("错误提到鉴权/令牌", "令牌" in str(bad_track.errors[0]) or "401" in str(bad_track.errors[0]),
              bad_track.errors[0])

    print("6. 干净下线（bye）")
    await plugin.disconnect()
    task.cancel()
    try:
        await task
    except (asyncio.CancelledError, Exception):
        pass
    await wait_for("服务端不再看到本实例", lambda: asyncio.sleep(
        0, result=not any(
            i.get("instance_id") == plugin.instance_id
            for i in ((find_plugin(PLUGIN_ID) or {}).get("instances") or [])
        )
    ))

    print()
    if FAILED:
        print(f"❌ {len(FAILED)} 项失败：")
        for name in FAILED:
            print(f"   - {name}")
        sys.exit(1)
    print("✅ 全部通过")


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except AssertionError as exc:
        print(f"\n❌ 断言失败：{exc}")
        sys.exit(1)
