#!/usr/bin/env python3
"""插件 v2 接入的手工冒烟测试。

不是自动化测试套件的一部分 —— 它需要跑起来的服务端和一份 .env。用途是在
改动 `plugins::manager` / `main.rs` 的 WS 分派后，快速确认整条链路还通：
握手鉴权 → hello → register → 工具真的进了注册表 → 顶替 / 错误码 / bye。

    PORT=3100 cargo run &
    python3 plugin/tests/smoke_ws.py 3100
"""

import asyncio
import json
import os
import sys
import urllib.request

import websockets

PORT = sys.argv[1] if len(sys.argv) > 1 else "3100"
BASE = f"http://127.0.0.1:{PORT}"
WS = f"ws://127.0.0.1:{PORT}/api/plugin-ws"


def read_token():
    # 本文件在 plugin/tests/ 下：tests → plugin → 仓库根，往上三层
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    with open(os.path.join(root, ".env")) as f:
        for line in f:
            if line.startswith("PLUGIN_REGISTER_TOKEN="):
                return line.split("=", 1)[1].strip()
    raise SystemExit("❌ .env 里没有 PLUGIN_REGISTER_TOKEN")


TOKEN = read_token()
FAILED = []


def check(name, cond, detail=""):
    print(f"  {'✅' if cond else '❌'} {name}{'' if cond else '  ← ' + str(detail)}")
    if not cond:
        FAILED.append(name)


async def recv_json(ws, expect_id=None):
    """读到一条带 id 的消息（跳过通知）。"""
    while True:
        msg = json.loads(await asyncio.wait_for(ws.recv(), timeout=5))
        if expect_id is None or msg.get("id") == expect_id:
            return msg


async def main():
    print("1. 鉴权：不带 token 应被拒")
    try:
        async with websockets.connect(WS) as ws:
            await ws.recv()
        check("无 token 被拒", False, "居然连上了")
    except Exception as e:
        # websockets 对握手期的非 101 响应抛 InvalidStatus
        check("无 token 被拒", "401" in str(e), e)

    print("2. 鉴权：错误 token 应被拒")
    try:
        async with websockets.connect(f"{WS}?token=wrong") as ws:
            await ws.recv()
        check("错误 token 被拒", False, "居然连上了")
    except Exception as e:
        check("错误 token 被拒", "401" in str(e), e)

    print("3. 协议版本不符 → 应回 Failure 并断开")
    async with websockets.connect(f"{WS}?token={TOKEN}") as ws:
        await ws.send(json.dumps({
            "id": "c-1", "method": "hello",
            "params": {"protocol_version": "1", "plugin_id": "editor", "instance_id": "tab-1"},
        }))
        msg = await recv_json(ws, "c-1")
        check("version 不符回错误码", msg.get("error", {}).get("code") == "PROTOCOL_VERSION_MISMATCH", msg)

    print("4. `fs` / `web` 现在是**普通**命名空间 → 应被接受")
    # 内置工具已经全部下沉到客户端（`clients/host-tools`），而它的 plugin_id 是
    # `host`、要提供的正是 `fs.*` 与 `web.*`。再禁止 `fs` 就等于禁止唯一能提供
    # 这些工具的那个客户端。谁占用哪个命名空间由注册时的归属检查裁决。
    async with websockets.connect(f"{WS}?token={TOKEN}") as ws:
        await ws.send(json.dumps({
            "id": "c-1", "method": "hello",
            "params": {"protocol_version": "2", "plugin_id": "fs", "instance_id": "tab-1"},
        }))
        msg = await recv_json(ws, "c-1")
        check("fs 被接受", msg.get("result", {}).get("ok") is True, msg)
        await ws.send(json.dumps({"id": "c-2", "method": "bye"}))
        await recv_json(ws, "c-2")

    print("4b. 一条连接拥有多个命名空间（`host` 同时提供 fs.* 与 web.*）")
    # 这是把「命名空间」与「plugin_id」拆成两个键的**唯一理由**：连接、会话绑定、
    # 状态快照全都按 plugin_id 索引，而工具名用命名空间。两者不再一一对应。
    async with websockets.connect(f"{WS}?token={TOKEN}") as ws:
        await ws.send(json.dumps({
            "id": "c-1", "method": "hello",
            "params": {"protocol_version": "2", "plugin_id": "host",
                       "instance_id": "host-1", "label": "本机"},
        }))
        await recv_json(ws, "c-1")
        await ws.send(json.dumps({
            "id": "c-2", "method": "register",
            "params": {"tools": [
                {"name": "read_file", "namespace": "fs",
                 "description": "读文件", "parameters": {"type": "object"}},
                {"name": "search", "namespace": "web",
                 "description": "搜索", "parameters": {"type": "object"}},
            ]},
        }))
        res = (await recv_json(ws, "c-2")).get("result", {})
        check("两个命名空间都注册成功",
              res.get("registered") == ["fs.read_file", "web.search"], res)

        with urllib.request.urlopen(f"{BASE}/api/tools") as r:
            tools = json.load(r)
        owned = {t["name"] for t in tools if t["name"] in ("fs.read_file", "web.search")}
        check("/api/tools 里两个命名空间都在", owned == {"fs.read_file", "web.search"}, tools)

        print("4c. 同一插件的第二个实例 bye → 工具**不能**掉")
        # 工具是**类型级**的：只有一个 plugin_id 的**全部**实例都离线才摘。
        # 按实例摘的话，关掉一个客户端会让另一个在线客户端的工具凭空消失。
        # 这也顺带守住「摘除是按归属、不是按名字前缀」——`host` 拥有 `fs`/`web`，
        # 按前缀 `host.` 去删是删不掉任何东西的。
        async with websockets.connect(f"{WS}?token={TOKEN}") as ws2:
            await ws2.send(json.dumps({
                "id": "c-1", "method": "hello",
                "params": {"protocol_version": "2", "plugin_id": "host",
                           "instance_id": "host-2", "label": "本机（第二个）"},
            }))
            await recv_json(ws2, "c-1")
            await ws2.send(json.dumps({
                "id": "c-2", "method": "register",
                "params": {"tools": [
                    {"name": "read_file", "namespace": "fs",
                     "description": "读文件", "parameters": {"type": "object"}},
                    {"name": "search", "namespace": "web",
                     "description": "搜索", "parameters": {"type": "object"}},
                ]},
            }))
            await recv_json(ws2, "c-2")
            # ws2 在这里 bye 并断开
        await asyncio.sleep(0.4)
        with urllib.request.urlopen(f"{BASE}/api/tools") as r:
            tools = json.load(r)
        still = {t["name"] for t in tools if t["name"] in ("fs.read_file", "web.search")}
        check("一个实例断开后工具仍在", still == {"fs.read_file", "web.search"}, tools)

        # ws（host-1）在这里断开 —— 这个 plugin_id 才算全部离线
    await asyncio.sleep(0.4)
    with urllib.request.urlopen(f"{BASE}/api/tools") as r:
        tools = json.load(r)
    gone = {t["name"] for t in tools if t["name"] in ("fs.read_file", "web.search")}
    check("最后一个实例断开后工具被摘掉", gone == set(), tools)

    print("5. 正常接入 + register")
    async with websockets.connect(f"{WS}?token={TOKEN}") as ws:
        await ws.send(json.dumps({
            "id": "c-1", "method": "hello",
            "params": {"protocol_version": "2", "plugin_id": "editor",
                       "instance_id": "tab-1", "label": "a.ts", "version": "0.1.0"},
        }))
        msg = await recv_json(ws, "c-1")
        check("hello 成功", msg.get("result", {}).get("ok") is True, msg)
        check("hello 回带身份",
              msg.get("result", {}).get("instance_id") == "tab-1", msg)

        await ws.send(json.dumps({
            "id": "c-2", "method": "register",
            "params": {
                "tools": [
                    {"name": "insert_text", "chinese_name": "插入文本",
                     "group": "文本编辑.插入",
                     "description": "在光标处插入文本",
                     "parameters": {"type": "object", "properties": {"text": {"type": "string"}}}},
                    {"name": "bad.name", "description": "名字里有点号", "parameters": {}},
                    {"name": "bad_group", "description": "分组里有空段",
                     "group": "a..b", "parameters": {}},
                ],
                "states": [
                    {"key": "cursor", "chinese_name": "光标", "description": "当前光标位置",
                     "schema": {"type": "integer"}},
                    {"key": "has.dot", "description": "非法", "schema": {}},
                ],
            },
        }))
        msg = await recv_json(ws, "c-2")
        res = msg.get("result", {})
        # `registered` 里工具与状态**混在一起**（协议 §5.2：「都是完整名」）。
        # 只断言工具的话，状态声明得好好的插件从这里看不出任何迹象。
        check("合法工具与状态已注册",
              res.get("registered") == ["editor.insert_text", "editor.cursor"], msg)
        # 名字里带点号的工具与状态、以及**分组非法**的工具，逐个记入 rejected。
        # 分组那条是有意为之：非法分组拒绝**整条工具**，而不是丢掉 group 照收 ——
        # 静默丢弃会让作者以为声明生效了，面板却显示成另一组。
        rejected_names = {r["name"] for r in res.get("rejected", [])}
        check("非法条目被逐条拒绝",
              rejected_names == {"editor.bad.name", "editor.has.dot", "editor.bad_group"},
              msg)

        # 通知：无 id，不应有响应
        await ws.send(json.dumps({
            "method": "state.update", "params": {"values": {"cursor": 12, "gone": None}},
        }))

        print("6. 列表接口应反映在线实例与状态")
        await asyncio.sleep(0.3)
        with urllib.request.urlopen(f"{BASE}/api/plugins") as r:
            plugins = json.load(r)["plugins"]
        ed = next((p for p in plugins if p["plugin_id"] == "editor"), None)
        check("插件出现在列表里", ed is not None, plugins)
        if ed:
            check("online = true", ed["online"] is True, ed)
            check("实例名正确", ed["instances"][0]["label"] == "a.ts", ed["instances"])
            check("状态快照已收到", ed["instances"][0]["state_values"].get("cursor") == 12, ed["instances"])
            # 清单里只能有**真正注册成功**的条目：被拒的 `bad.name` / `has.dot`
            # 不得出现在这里，否则离线时面板会谎报一个不存在的工具
            check("工具数 = 1", ed["tool_count"] == 1, ed)
            check("清单里没有非法工具", ed["tools"] == ["insert_text"], ed["tools"])
            check("状态数 = 1", len(ed["states"]) == 1, ed)

            # 分组要一路走到前端的候选清单里 —— 这是「校验接在注册路径上、
            # 且真的存下来并吐出去了」唯一的端到端证据。只验 register 的应答
            # 不够：那证明的是收下了，不是面板拿得到。
            with urllib.request.urlopen(f"{BASE}/api/tools") as r:
                tools = json.load(r)
            it = next((t for t in tools if t["name"] == "editor.insert_text"), None)
            check("工具在 /api/tools 里", it is not None, tools)
            if it:
                check("分组透传到 /api/tools", it.get("group") == "文本编辑.插入", it)
            # 分组是**插件的**契约：内置工具已经没有了，任何在 `/api/tools` 里
            # 露面的工具都来自某个插件，它就该带着自己的分组。
            no_group = [t["name"] for t in tools if not t.get("group")]
            check("每个在册工具都有分组", no_group == [], no_group)

        print("7. instance.update 改名")
        await ws.send(json.dumps({"method": "instance.update", "params": {"label": "b.ts"}}))
        await asyncio.sleep(0.3)
        with urllib.request.urlopen(f"{BASE}/api/plugins") as r:
            plugins = json.load(r)["plugins"]
        ed = next(p for p in plugins if p["plugin_id"] == "editor")
        check("改名生效", ed["instances"][0]["label"] == "b.ts", ed["instances"])

        print("8. 同一实例再连一次 → 旧连接应收到 4409")
        async with websockets.connect(f"{WS}?token={TOKEN}") as ws2:
            await ws2.send(json.dumps({
                "id": "c-1", "method": "hello",
                "params": {"protocol_version": "2", "plugin_id": "editor",
                           "instance_id": "tab-1", "label": "a.ts"},
            }))
            await recv_json(ws2, "c-1")
            # 旧连接（ws）此刻应被关闭
            try:
                while True:
                    await asyncio.wait_for(ws.recv(), timeout=3)
            except websockets.ConnectionClosed as e:
                check("旧连接被顶替（4409）", e.rcvd and e.rcvd.code == 4409, e)
            except asyncio.TimeoutError:
                check("旧连接被顶替（4409）", False, "旧连接没有被关闭")

    print("9. 全部断开后：工具应被摘掉，记录仍在")
    await asyncio.sleep(0.4)
    with urllib.request.urlopen(f"{BASE}/api/plugins") as r:
        plugins = json.load(r)["plugins"]
    ed = next((p for p in plugins if p["plugin_id"] == "editor"), None)
    check("离线后仍在列表（缓存）", ed is not None, plugins)
    if ed:
        check("online = false", ed["online"] is False, ed)
        check("实例列表为空", ed["instances"] == [], ed)

    print("10. bye 应被正常接受")
    async with websockets.connect(f"{WS}?token={TOKEN}") as ws3:
        await ws3.send(json.dumps({
            "id": "c-1", "method": "hello",
            "params": {"protocol_version": "2", "plugin_id": "editor", "instance_id": "tab-9"},
        }))
        await recv_json(ws3, "c-1")
        await ws3.send(json.dumps({"id": "c-2", "method": "bye"}))
        msg = await recv_json(ws3, "c-2")
        check("bye 得到确认", msg.get("result", {}).get("ok") is True, msg)
        try:
            await asyncio.wait_for(ws3.recv(), timeout=3)
            check("bye 后连接关闭", False, "服务端没关连接")
        except websockets.ConnectionClosed:
            check("bye 后连接关闭", True)

    print("11. 未知方法应回错误但**不**断开")
    async with websockets.connect(f"{WS}?token={TOKEN}") as ws4:
        await ws4.send(json.dumps({
            "id": "c-1", "method": "hello",
            "params": {"protocol_version": "2", "plugin_id": "editor", "instance_id": "tab-x"},
        }))
        await recv_json(ws4, "c-1")
        await ws4.send(json.dumps({"id": "c-2", "method": "some.future.method", "params": {}}))
        msg = await recv_json(ws4, "c-2")
        check("未知方法回 UNKNOWN_METHOD",
              msg.get("error", {}).get("code") == "UNKNOWN_METHOD", msg)
        await ws4.send(json.dumps({"id": "c-3", "method": "bye"}))
        msg = await recv_json(ws4, "c-3")
        check("未知方法后连接仍可用", msg.get("result", {}).get("ok") is True, msg)

    print()
    if FAILED:
        print(f"❌ {len(FAILED)} 项失败: {FAILED}")
        sys.exit(1)
    print("✅ 全部通过")


asyncio.run(main())
