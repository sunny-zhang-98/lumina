"""agent_plugin —— 用 Python 给 Agent 系统写外部插件。

**你只写回调，不碰 WebSocket。** 连接、`hello` 握手、`register` 报备、`id` 配对、
掉线重连、被顶替后换实例，全部由本模块负责。


协议速览
========

    插件（你的进程）  ──① WS /api/plugin-ws（握手鉴权一次）──►  Agent 系统
                      ──② hello   报明身份 ─────────────────►
                      ──③ register 声明工具与状态（幂等）────►
                                ── 连接保持 ──
                      ◄── invoke    用户对话触发工具调用 ────
                      ──► {ok, result, render?}
                      ◄── state.get 每轮 LLM 调用前拉取 ─────
                      ──► {ok, values:{…}}

  插件是 push 接入的：你主动连上去报备自己。系统**不需要**能连上你 ——
  所以插件在 NAT 后面、在容器里都能工作，不需要开放任何入站端口。

  与 v1 最大的区别：调用方向反了。v1 要你自己起一个 HTTP 服务、声明 base_url，
  系统回调 /invoke；v2 是同一条连接上的一问一答，没有 base_url、没有回调 token。


工具 与 状态：两种东西
======================

  这是 v2 的核心区别，也是最容易用错的地方。

    工具（tools）  模型**主动调**，有入参，结果作为工具结果进对话历史
    状态（states） 系统**每轮自动取**，无入参，值拼进 system 的「环境状态」块

  判据是「这件事会不会改变世界」：会改变的是工具，只观察的是状态。

  「读光标位置」应该是**状态**而不是工具 —— 做成工具的话，模型得先想起来调它，
  而且每调一次就烧一轮往返；做成状态，它每轮自动就在上下文里。
  反过来「插入文本」必须是工具，因为只有模型知道该插什么。


硬约束（违反会被系统拒绝）
==========================

  plugin_id        ^[a-z0-9][a-z0-9-]*$  —— 禁大写、禁 `.`、禁 `_`
  工具 name        ^[a-zA-Z0-9_-]+$      —— 禁 `.`
  状态 key         ^[a-zA-Z0-9_-]+$      —— 禁 `.`
  protocol_version 必须等于 "2"
  鉴权             握手需要 PLUGIN_REGISTER_TOKEN；未配置时系统返回 HTTP 503

  为什么 plugin_id 不能有下划线：系统内部用点号命名（editor.insert_text），
  发给 LLM 时转成下划线（editor_insert_text）。若命名空间含下划线，
  `x` + `y_z` 与 `x_y` + `z` 都会得到 `x_y_z`，转换不再唯一。

  这些在**声明时**就会抛（`Plugin.tool` / `Plugin.state`），不会等系统拒你。


错误语义
========

  业务失败（参数不对、上游报错、权限不足……）
      抛 `ToolError("当前文件是只读的", "READONLY")`。系统会把 message 原样
      交给 LLM，模型据此调整后重试 —— 所以要写清楚、可操作。不要写
      `EACCES: permission denied, open '/a.ts'`，那对模型毫无用处。

  插件内部的意外异常
      自动兜成 `PLUGIN_INTERNAL` 的业务失败，信息里带异常类型。连接不会断。

  协议层失败（鉴权、消息不合法）
      由本模块处理并关闭连接，你不用管。


命名之后
========

  注册成功只是进了「可用工具池」。工具还必须被加进某个角色的白名单，
  LLM 才看得见、调得动（在前端「角色」面板里勾选，并决定是否自动执行）。
  状态同理 —— 勾选后每轮自动注入，不勾就完全不参与。


最小例子
========

    import time
    from agent_plugin import Plugin, ToolError

    STARTED = time.time()
    plugin = Plugin(id="demo", label="演示插件", version="0.1.0")

    @plugin.tool("echo",
                 description="把输入原样返回。用户想验证插件连通性时使用。",
                 parameters={"type": "object",
                             "properties": {"text": {"type": "string",
                                                     "description": "要回显的文本"}},
                             "required": ["text"]})
    def echo(input, ctx):
        if not input.get("text"):
            raise ToolError("缺少参数 text", "BAD_INPUT")
        return f"你说的是：{input['text']}"

    @plugin.state("uptime", description="本插件已运行的秒数。", schema={"type": "number"})
    def uptime():
        return round(time.time() - STARTED, 1)

    if __name__ == "__main__":
        plugin.run()          # 读 AGENT_PLUGIN_URL / AGENT_PLUGIN_TOKEN

完整规范见 plugin/protocol/plugin-protocol-v2.md。
"""

from __future__ import annotations

import asyncio
import contextlib
import inspect
import json
import logging
import os
import random
import re
import time
import unicodedata
from dataclasses import dataclass
from typing import Any, Callable, Dict, List, Optional

__all__ = [
    "PROTOCOL_VERSION",
    "Plugin",
    "ToolContext",
    "ToolError",
    "ToolResult",
    "ok",
]

PROTOCOL_VERSION = "2"

DEFAULT_URL = "ws://127.0.0.1:3000/api/plugin-ws"

# 握手应答超时。hello / register 都在建连后立刻发，正常是毫秒级。
_HANDSHAKE_TIMEOUT = 10.0

# 单帧体积上限，与协议一致（1 MB）。超了服务端会以协议错误断开。
_MAX_FRAME_BYTES = 1024 * 1024

_CLOSE_NORMAL = 1000
_CLOSE_PROTOCOL_ERROR = 4400
_CLOSE_UNAUTHORIZED = 4401
_CLOSE_SUPERSEDED = 4409

_RE_PLUGIN_ID = re.compile(r"^[a-z0-9][a-z0-9-]*$")
_RE_LOCAL_NAME = re.compile(r"^[a-zA-Z0-9_-]+$")

_GROUP_MAX_LEN = 64

log = logging.getLogger("agent_plugin")


# ─────────────────────────────────────────────────────────────────────────────
# 异常与返回值
# ─────────────────────────────────────────────────────────────────────────────


class ToolError(Exception):
    """业务失败。`message` 会被原样放进模型的上下文，所以要写清楚、可操作。

    与「插件崩了」是两回事：抛出它意味着**工具正常工作了，只是这次没做成**，
    模型可以据此换个参数重试。

        raise ToolError("项目 group/repo 不存在，请先用 list_repos 确认项目路径", "NOT_FOUND")
    """

    def __init__(self, message: str, code: str = ""):
        super().__init__(message)
        self.message = message
        self.code = code


@dataclass(frozen=True)
class ToolResult:
    """工具的富返回值。只想要一句文本的话，直接 `return "…"` 就行。"""

    result: Optional[str] = None
    render: Optional[Dict[str, Any]] = None


def ok(result: str, render: Optional[Dict[str, Any]] = None) -> ToolResult:
    """构造带结果视图的返回值。

        return ok("已创建 issue #42", render={
            "kind": "view",
            "html": "<div id='o'></div>",
            "data": {"number": 42},
            "height": 120,
        })

    `html` 会在沙箱 iframe 内渲染，通过 `window.__AGENT_DATA` 读取 `data`。
    `kind` 目前只支持 `"view"`；写错只会退化成纯文本展示，不会让调用失败。
    """
    return ToolResult(result=result, render=render)


@dataclass(frozen=True)
class ToolContext:
    """本次调用的上下文。可以不读它，但读得到的东西都在这儿。

    `tool_use_id` 是模型侧的工具调用 id，**可以当幂等键用** —— 系统重试时是同一个值。
    """

    session_id: str = ""
    tool_use_id: str = ""
    plugin_id: str = ""
    instance_id: str = ""

    @classmethod
    def from_wire(cls, data: Any) -> "ToolContext":
        if not isinstance(data, dict):
            return cls()
        return cls(
            session_id=str(data.get("session_id") or ""),
            tool_use_id=str(data.get("tool_use_id") or ""),
            plugin_id=str(data.get("plugin_id") or ""),
            instance_id=str(data.get("instance_id") or ""),
        )


# ─────────────────────────────────────────────────────────────────────────────
# 声明时的校验 —— 名字里带个点这种错，应该在这里就炸，而不是等系统拒
# ─────────────────────────────────────────────────────────────────────────────


def _check_plugin_id(plugin_id: str) -> None:
    if not _RE_PLUGIN_ID.match(plugin_id):
        raise ValueError(
            f"plugin_id 非法：{plugin_id!r}。只能是小写字母、数字、连字符，"
            "且首字符是字母或数字（禁大写、禁 `.`、禁 `_`）"
        )


def _check_local_name(kind: str, name: str) -> None:
    if not _RE_LOCAL_NAME.match(name):
        raise ValueError(
            f"{kind}名非法：{name!r}。只能是字母、数字、下划线、连字符（**禁点号**）"
        )


def _check_group(group: str) -> None:
    """分组校验只做防爆：每段非空、无控制字符、总长 ≤ 64。

    与系统侧的规则一一对应（见协议第 5.2 节）。校验放在声明时，
    是为了让「写错了」在插件启动那一刻就报出来。
    """
    if not group:
        return
    if len(group) > _GROUP_MAX_LEN:
        raise ValueError(f"group 过长：{len(group)} 字符，上限 {_GROUP_MAX_LEN}")
    if any(unicodedata.category(ch) == "Cc" for ch in group):
        raise ValueError(f"group 含有控制字符：{group!r}")
    if any(not seg.strip() for seg in group.split(".")):
        raise ValueError(f"group 按 `.` 分段后每段不能为空：{group!r}")


def _normalize_url(url: str) -> str:
    """把 `http://host:3000` 这类写法也接住 —— 免得有人照着 HTTP 的习惯填。"""
    url = url.strip()
    if url.startswith("https://"):
        url = "wss://" + url[len("https://") :]
    elif url.startswith("http://"):
        url = "ws://" + url[len("http://") :]
    if url.startswith(("ws://", "wss://")) and "/api/" not in url:
        url = url.rstrip("/") + "/api/plugin-ws"
    return url


# ─────────────────────────────────────────────────────────────────────────────
# 内部：连接层。只认帧，不认工具和状态。
# ─────────────────────────────────────────────────────────────────────────────


class _Fatal(Exception):
    """确定性错误，重连不会让它变对（协议版本不符、令牌不对、端点没开）。"""


class _Superseded(Exception):
    """被同身份的更新连接顶替（4409）。应当换一个 instance_id 再连。"""


def _close_info(exc: BaseException) -> Any:
    """从 ConnectionClosed 里挖出 (code, reason)，兼容各版本 websockets。"""
    for holder in (getattr(exc, "rcvd", None), exc):
        if holder is None:
            continue
        code = getattr(holder, "code", None)
        if code is not None:
            return code, getattr(holder, "reason", "") or ""
    return None, ""


def _header_kwarg() -> str:
    """websockets 在 13/14 之间把 `extra_headers` 改名成了 `additional_headers`。

    与其钉死一个小版本，不如问一次签名 —— 两个名字都支持。返回空串表示这个
    实现两样都不认，那就退回用 query 传 token。
    """
    import websockets

    try:
        params = inspect.signature(websockets.connect).parameters
    except (TypeError, ValueError):
        return ""
    for name in ("additional_headers", "extra_headers"):
        if name in params:
            return name
    return ""


# ─────────────────────────────────────────────────────────────────────────────
# 插件
# ─────────────────────────────────────────────────────────────────────────────


@dataclass
class _Tool:
    name: str
    description: str
    parameters: Dict[str, Any]
    namespace: str = ""
    chinese_name: str = ""
    group: str = ""
    view_html: Optional[str] = None
    handler: Optional[Callable[..., Any]] = None
    preview_handler: Optional[Callable[..., Any]] = None

    def payload(self) -> Dict[str, Any]:
        out: Dict[str, Any] = {
            "name": self.name,
            "description": self.description,
            "parameters": self.parameters,
        }
        if self.namespace:
            out["namespace"] = self.namespace
        if self.chinese_name:
            out["chinese_name"] = self.chinese_name
        if self.group:
            out["group"] = self.group
        if self.view_html:
            out["view_html"] = self.view_html
        # 声明与实现同源：给了 preview 处理器就等于声明支持预览，不可能对不上
        if self.preview_handler is not None:
            out["preview"] = True
        return out


@dataclass
class _State:
    key: str
    description: str
    schema: Dict[str, Any]
    chinese_name: str = ""
    view_html: Optional[str] = None
    getter: Optional[Callable[[], Any]] = None

    def payload(self) -> Dict[str, Any]:
        out: Dict[str, Any] = {
            "key": self.key,
            "description": self.description,
            "schema": self.schema,
        }
        if self.chinese_name:
            out["chinese_name"] = self.chinese_name
        if self.view_html:
            out["view_html"] = self.view_html
        return out


class Plugin:
    """一个插件。

    工具和状态用装饰器声明，然后 `run()` 就完事了：

        plugin = Plugin(id="editor", label="a.ts")

        @plugin.tool("insert_text", description="…", parameters={…})
        def insert_text(input, ctx): ...

        @plugin.state("cursor", description="…")
        def cursor(): ...

        plugin.run()

    构造参数缺省时从环境变量读：

        AGENT_PLUGIN_URL       默认 ws://127.0.0.1:3000/api/plugin-ws
                               （填 http://host:3000 也会被接住）
        AGENT_PLUGIN_TOKEN     对应系统侧的 PLUGIN_REGISTER_TOKEN
        AGENT_PLUGIN_ID        id 的兜底来源
        AGENT_PLUGIN_INSTANCE_ID  instance_id 的兜底来源
    """

    def __init__(
        self,
        id: str = "",
        *,
        label: str = "",
        version: str = "",
        instance_id: Optional[str] = None,
        url: Optional[str] = None,
        token: Optional[str] = None,
        reconnect: bool = True,
        backoff_base: float = 1.0,
        backoff_max: float = 30.0,
    ):
        plugin_id = (
            id or os.environ.get("AGENT_PLUGIN_ID") or os.environ.get("PLUGIN_ID", "")
        )
        if not plugin_id:
            raise ValueError("缺少 id：请传入 id= 或设置环境变量 AGENT_PLUGIN_ID")
        _check_plugin_id(plugin_id)

        self.id = plugin_id
        self.label = label
        self.version = version

        # 进程内生成一次，之后固定不变。Python 插件没有「标签页刷新」这回事，
        # 所以不需要像浏览器那样持久化 —— 进程重启就是一个新实例，
        # 而旧连接的 TCP 一断，系统立刻就知道。
        self.instance_id = (
            instance_id
            or os.environ.get("AGENT_PLUGIN_INSTANCE_ID")
            or f"py-{os.urandom(4).hex()}"
        )

        self.url = _normalize_url(
            url or os.environ.get("AGENT_PLUGIN_URL") or DEFAULT_URL
        )
        self.token = (
            token if token is not None else os.environ.get("AGENT_PLUGIN_TOKEN", "")
        )
        self.reconnect = reconnect
        self.backoff_base = backoff_base
        self.backoff_max = backoff_max

        self._tools: Dict[str, _Tool] = {}
        self._states: Dict[str, _State] = {}
        self._listeners: Dict[str, List[Callable[..., Any]]] = {}

        self._ws: Any = None
        self._loop: Optional[asyncio.AbstractEventLoop] = None
        self._closing = False
        self._counter = 0
        self._pending: Dict[str, asyncio.Future] = {}
        self._send_lock: Optional[asyncio.Lock] = None

        self._state_snapshot: Dict[str, Any] = {}
        self._state_dirty: set = set()
        self._flush_task: Optional[asyncio.Task] = None

    # ── 声明 ────────────────────────────────────────────────────────────────

    def tool(
        self,
        name: str,
        *,
        description: str,
        parameters: Optional[Dict[str, Any]] = None,
        namespace: str = "",
        chinese_name: str = "",
        group: str = "",
        view_html: Optional[str] = None,
        preview: Optional[Callable[..., Any]] = None,
    ) -> Callable[[Callable[..., Any]], Callable[..., Any]]:
        """声明一个工具（模型主动调）。

        `description` 是**写给模型看的**，直接决定它会不会在对的时机调用 ——
        写清楚「什么时候该用」，而不只是「它做什么」。

        `parameters` 是标准 JSON Schema，每个属性都建议写 description。
        缺省是空对象（无参数工具）。字段名与协议一致（协议里就叫 parameters）。

        `namespace` 是工具名里的命名空间前缀，缺省取 `plugin_id`。只有当一条
        连接要同时提供多个命名空间（比如本地环境客户端既给 `fs.*` 又给
        `web.*`）时才需要写 —— 命名空间只决定工具名，`plugin_id` 才是连接、
        会话绑定和状态的键。

        `group` 形如 `"文本编辑.插入"`，**只影响面板展示**：不进工具名、
        不进发给模型的请求、也不影响用户在角色里存的白名单。所以以后重新
        分组不必改名。面板取第一段作标题，不写就回落到命名空间。

        `preview` 是**执行前预览**处理器，签名与主处理器相同。给了它就等于声明
        本工具支持预览，系统只对需要审批的工具发起预览调用，把结果显示在确认
        卡片上（典型用法：一个 diff）。**它必须无副作用** —— 用户可能最终拒绝，
        也可能此后系统再也不调主处理器。算不出预览就 `raise ToolError(...)`：
        系统一律当作「没有预览」，卡片退回显示原始参数，审批不受影响。
        """
        _check_local_name("工具", name)
        _check_group(group)
        if not description:
            raise ValueError(
                f"工具 {name!r} 缺少 description：模型靠它决定什么时候调用"
            )

        def decorate(fn: Callable[..., Any]) -> Callable[..., Any]:
            self._tools[name] = _Tool(
                name=name,
                description=description,
                parameters=parameters or {"type": "object", "properties": {}},
                namespace=namespace,
                chinese_name=chinese_name,
                group=group,
                view_html=view_html,
                handler=fn,
                preview_handler=preview,
            )
            return fn

        return decorate

    def state(
        self,
        key: str,
        *,
        description: str,
        schema: Optional[Dict[str, Any]] = None,
        chinese_name: str = "",
        view_html: Optional[str] = None,
    ) -> Callable[[Callable[[], Any]], Callable[[], Any]]:
        """声明一个状态（系统每轮自动取）。

        取值的函数**要快** —— 系统给 `state.get` 的超时是 500ms，而且每轮对话
        都会调。读内存里的变量，别在这做 I/O。

        返回 `None` 表示「此刻没有值」，系统会把它标成不可用（而不是当错误）。
        """
        _check_local_name("状态", key)
        if not description:
            raise ValueError(f"状态 {key!r} 缺少 description：模型靠它理解这个值意味着什么")

        def decorate(fn: Callable[[], Any]) -> Callable[[], Any]:
            self._states[key] = _State(
                key=key,
                description=description,
                schema=schema or {},
                chinese_name=chinese_name,
                view_html=view_html,
                getter=fn,
            )
            return fn

        return decorate

    # ── 事件 ────────────────────────────────────────────────────────────────

    def on(self, event: str, callback: Callable[..., Any]) -> None:
        """订阅事件：`registered` / `status` / `error` / `invoked`。"""
        self._listeners.setdefault(event, []).append(callback)

    def _emit(self, event: str, *args: Any) -> None:
        for cb in self._listeners.get(event, ()):
            try:
                cb(*args)
            except Exception:  # noqa: BLE001 —— 监听器自己的 bug 不该拖垮连接
                log.exception("事件 %s 的监听器抛异常", event)

    # ── 运行时 API ──────────────────────────────────────────────────────────

    def set_label(self, label: str) -> None:
        """改展示名。`instance_id` 不变 —— 会话的绑定和勾选都不受影响。"""
        self.label = label
        self._notify("instance.update", {"label": label})

    def push_state(self, values: Dict[str, Any]) -> None:
        """主动推状态快照（`state.update`）。

        推 `None` 表示删掉该 key。多次调用会合并，最多每 100ms 发一次。

        **不推也能工作** —— 系统优先现调 `get()`，推上来的只在超时/离线时兜底，
        外加让前端面板能显示实时值。
        """
        self._state_snapshot.update(values)
        self._state_dirty.update(values.keys())
        if self._loop is None:
            return
        if self._flush_task is None or self._flush_task.done():
            self._flush_task = self._loop.create_task(self._flush_after(0.1))

    async def _flush_after(self, delay: float) -> None:
        await asyncio.sleep(delay)
        if not self._state_dirty:
            return
        values = {k: self._state_snapshot.get(k) for k in self._state_dirty}
        self._state_dirty.clear()
        try:
            await self._notify_async("state.update", {"values": values})
        except Exception:  # noqa: BLE001 —— 推快照失败不值得断连接
            log.debug("state.update 推送失败", exc_info=True)

    # ── 入口 ────────────────────────────────────────────────────────────────

    def run(self) -> None:
        """连上去并一直服务。Ctrl-C 会干净地下线。"""
        if not logging.getLogger().handlers:
            logging.basicConfig(
                level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s"
            )
        try:
            asyncio.run(self.serve_forever())
        except KeyboardInterrupt:
            log.info("收到中断，已下线")

    async def serve_forever(self) -> None:
        """`run()` 的 async 版本，用于嵌进已有的 event loop。"""
        self._loop = asyncio.get_running_loop()
        attempt = 0

        while not self._closing:
            try:
                await self._serve_once()
                return  # 正常结束（收到正常关闭码）
            except _Fatal as exc:
                self._emit("error", exc)
                return
            except _Superseded:
                # 有另一个进程拿着同样的 instance_id 连上来了。继续用下去
                # 只会互顶，换一个就各走各的。
                self.instance_id = f"py-{os.urandom(4).hex()}"
                log.warning("实例被顶替，换成 %s 后立即重连", self.instance_id)
                attempt = 0
                continue
            except asyncio.CancelledError:
                raise
            except Exception as exc:  # noqa: BLE001
                self._emit("error", exc)

            if self._closing or not self.reconnect:
                return

            attempt += 1
            delay = self._backoff(attempt)
            self._emit("status", "offline", f"{delay:.1f}s 后重连")
            log.info("连接断开，%.1f 秒后重连（第 %d 次）", delay, attempt)
            await asyncio.sleep(delay)

    def _backoff(self, attempt: int) -> float:
        grown = min(self.backoff_base * 2 ** (attempt - 1), self.backoff_max)
        return grown * (0.75 + random.random() * 0.5)  # ±25% 抖动

    async def _serve_once(self) -> None:
        import websockets

        self._send_lock = asyncio.Lock()
        self._loop = asyncio.get_running_loop()

        headers = {}
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        kwarg = _header_kwarg()
        connect_kwargs: Dict[str, Any] = {"max_size": _MAX_FRAME_BYTES}
        if headers and kwarg:
            connect_kwargs[kwarg] = headers

        url = self.url
        if self.token and not kwarg:
            # 这个 websockets 版本两样都不认，退回 query。token 会进访问日志，
            # 是下策，但比连不上好。
            sep = "&" if "?" in url else "?"
            url = f"{url}{sep}token={self.token}"

        try:
            ws = await websockets.connect(url, **connect_kwargs)
        except Exception as exc:
            raise self._classify_connect_error(exc) from exc

        self._ws = ws
        reader = asyncio.create_task(self._read_loop(ws))
        try:
            await self._handshake()
            self._emit("status", "online", "")
            await reader
        finally:
            reader.cancel()
            with contextlib.suppress(BaseException):
                await reader
            self._ws = None
            self._fail_pending(ConnectionError("连接已关闭"))

    @staticmethod
    def _classify_connect_error(exc: Exception) -> Exception:
        """握手阶段的 HTTP 错误是可诊断的，别让它们退化成无信息的重连风暴。"""
        code = getattr(exc, "status_code", None)
        if code == 401:
            return _Fatal(
                "鉴权失败（HTTP 401）：令牌不正确，或服务端未配置 "
                "PLUGIN_REGISTER_TOKEN。不会自动重连 —— 换个令牌再来。"
            )
        if code == 503:
            return _Fatal(
                "服务端未开启插件接入（HTTP 503）：需要设置 PLUGIN_REGISTER_TOKEN。"
                "不会自动重连 —— 这是配置问题。"
            )
        return exc

    async def _handshake(self) -> None:
        hello = await self._request(
            "hello",
            {
                "protocol_version": PROTOCOL_VERSION,
                "plugin_id": self.id,
                "instance_id": self.instance_id,
                "label": self.label,
                "version": self.version,
            },
            _HANDSHAKE_TIMEOUT,
        )
        if not hello.get("ok"):
            raise _Fatal(f"hello 被拒绝：{hello}")

        result = await self._request(
            "register",
            {
                "tools": [t.payload() for t in self._tools.values()],
                "states": [s.payload() for s in self._states.values()],
            },
            _HANDSHAKE_TIMEOUT,
        )
        registered = list(result.get("registered") or [])
        rejected = list(result.get("rejected") or [])
        log.info("已注册 %d 项，被拒 %d 项", len(registered), len(rejected))
        for item in rejected:
            log.warning("被拒：%s —— %s", item.get("name"), item.get("reason"))
        self._emit("registered", result)

    async def _read_loop(self, ws: Any) -> None:
        try:
            async for raw in ws:
                try:
                    msg = json.loads(raw)
                except (ValueError, TypeError):
                    log.warning("收到非 JSON 帧，忽略")
                    continue
                if not isinstance(msg, dict):
                    continue

                msg_id = msg.get("id")
                if msg_id is not None and ("result" in msg or "error" in msg):
                    self._settle(msg_id, msg)
                elif msg_id is not None and "method" in msg:
                    # 系统发来的请求。**不 await** —— 系统会并发下发多个 invoke，
                    # 一个慢 handler 不该堵住整条连接（后面的 state.get 会撞上
                    # 它 500ms 的超时，表现为「插件好好的但状态全是不可用」）。
                    task = asyncio.create_task(self._serve_request(msg_id, msg))
                    task.add_done_callback(self._on_task_done)
                elif "method" in msg:
                    log.debug("收到通知：%s", msg.get("method"))
        except Exception as exc:  # noqa: BLE001
            code, reason = _close_info(exc)
            if code == _CLOSE_SUPERSEDED:
                raise _Superseded() from exc
            if code == _CLOSE_UNAUTHORIZED:
                raise _Fatal(
                    "鉴权失败（4401）：令牌不正确，或服务端未配置 "
                    "PLUGIN_REGISTER_TOKEN。不会自动重连 —— 换个令牌再来。"
                ) from exc
            if code == _CLOSE_PROTOCOL_ERROR:
                raise _Fatal(
                    f"协议错误（4400）：{reason or '服务端未说明原因'}。"
                    "不会自动重连 —— 重连不会让协议版本或名字变合法。"
                ) from exc
            if code == _CLOSE_NORMAL:
                return
            raise

    @staticmethod
    def _on_task_done(task: asyncio.Task) -> None:
        """把派发出去的 handler 的异常收掉，别让它变成「Task exception was never retrieved」。"""
        if task.cancelled():
            return
        exc = task.exception()
        if exc is not None:
            log.error("处理请求时未捕获的异常", exc_info=exc)

    async def _serve_request(self, msg_id: str, msg: Dict[str, Any]) -> None:
        method = msg.get("method")
        params = msg.get("params") or {}
        try:
            if method == "invoke":
                result = await self._handle_invoke(params)
            elif method == "preview":
                result = await self._handle_preview(params)
            elif method == "state.get":
                result = await self._handle_state_get(params)
            else:
                await self._send(
                    {
                        "id": msg_id,
                        "error": {
                            "code": "UNKNOWN_METHOD",
                            "message": f"不认识的方法：{method}",
                        },
                    }
                )
                return
        except Exception as exc:  # noqa: BLE001
            log.exception("处理方法 %s 时出错", method)
            await self._send(
                {
                    "id": msg_id,
                    "error": {
                        "code": "INTERNAL",
                        "message": f"{type(exc).__name__}: {exc}",
                    },
                }
            )
            return
        await self._send({"id": msg_id, "result": result})

    # ── 业务派发 ────────────────────────────────────────────────────────────

    async def _handle_invoke(self, params: Dict[str, Any]) -> Dict[str, Any]:
        name = params.get("tool") or ""
        tool = self._tools.get(name)
        if tool is None:
            return {
                "ok": False,
                "error": {
                    "code": "UNKNOWN_TOOL",
                    "message": f"插件没有注册名为 {name!r} 的工具（清单可能不同步，重连即可重新报备）",
                },
            }

        input_ = params.get("input") or {}
        ctx = ToolContext.from_wire(params.get("context"))
        started = time.monotonic()
        try:
            out = await _call_handler(tool.handler, input_, ctx)
        except ToolError as exc:
            self._emit("invoked", name, ctx, None, exc)
            return {"ok": False, "error": _error_payload(exc)}
        except Exception as exc:  # noqa: BLE001 —— 插件的 bug 要以可读文本回到 LLM
            log.exception("工具 %s 抛异常", name)
            self._emit("invoked", name, ctx, None, exc)
            return {
                "ok": False,
                "error": {
                    "code": "PLUGIN_INTERNAL",
                    "message": f"插件内部错误：{type(exc).__name__}: {exc}",
                },
            }

        log.debug("工具 %s 用时 %.1fms", name, (time.monotonic() - started) * 1000)
        self._emit("invoked", name, ctx, out, None)
        return _normalize_result(out)

    async def _handle_preview(self, params: Dict[str, Any]) -> Dict[str, Any]:
        """执行前预览。参数与 `invoke` 相同，应答也同构。

        与 `invoke` 的区别只有两处：**不发 `invoked` 事件**（这不是真执行），
        失败照旧回 `ok: False` —— 系统把它读作「没有预览」，而不是错误。
        """
        name = params.get("tool") or ""
        tool = self._tools.get(name)
        if tool is None:
            return {
                "ok": False,
                "error": {
                    "code": "UNKNOWN_TOOL",
                    "message": f"插件没有注册名为 {name!r} 的工具（清单可能不同步，重连即可重新报备）",
                },
            }
        if tool.preview_handler is None:
            # 系统只对声明了预览的工具发这个请求，走到这儿说明清单和实现对不上
            return {
                "ok": False,
                "error": {
                    "code": "NO_PREVIEW",
                    "message": f"工具 {name!r} 没有实现预览",
                },
            }

        try:
            out = await _call_handler(
                tool.preview_handler,
                params.get("input") or {},
                ToolContext.from_wire(params.get("context")),
            )
        except ToolError as exc:
            return {"ok": False, "error": _error_payload(exc)}
        except Exception as exc:  # noqa: BLE001 —— 预览失败只该让卡片退化，不该影响审批
            log.exception("工具 %s 预览抛异常", name)
            return {
                "ok": False,
                "error": {
                    "code": "PLUGIN_INTERNAL",
                    "message": f"插件内部错误：{type(exc).__name__}: {exc}",
                },
            }
        return _normalize_result(out)

    async def _handle_state_get(self, params: Dict[str, Any]) -> Dict[str, Any]:
        values: Dict[str, Any] = {}
        for key in params.get("keys") or []:
            state = self._states.get(key)
            if state is None or state.getter is None:
                continue
            try:
                value = await _call_getter(state.getter)
            except Exception:  # noqa: BLE001 —— 单个 key 坏了不该拖垮整组
                log.exception("状态 %s 取值失败", key)
                continue
            # 取不到值不要报 error —— 那是协议故障。省略该 key，
            # 系统会把它标成「不可用」。
            if value is not None:
                values[key] = value
        return {"ok": True, "values": values}

    # ── 帧收发 ──────────────────────────────────────────────────────────────

    async def _send(self, msg: Dict[str, Any]) -> None:
        ws = self._ws
        if ws is None:
            raise ConnectionError("连接未建立")
        lock = self._send_lock
        async with lock if lock is not None else _null_async_context():
            await ws.send(json.dumps(msg, ensure_ascii=False, default=str))

    async def _request(
        self, method: str, params: Optional[Dict[str, Any]], timeout: float
    ) -> Dict[str, Any]:
        self._counter += 1
        msg_id = f"c-{self._counter}"
        fut: asyncio.Future = asyncio.get_running_loop().create_future()
        self._pending[msg_id] = fut
        frame: Dict[str, Any] = {"id": msg_id, "method": method}
        if params is not None:
            frame["params"] = params
        await self._send(frame)
        try:
            return await asyncio.wait_for(fut, timeout)
        finally:
            self._pending.pop(msg_id, None)

    def _notify(self, method: str, params: Dict[str, Any]) -> None:
        """发通知（无 id，不等响应）。从同步上下文调用。"""
        if self._ws is None or self._loop is None:
            log.debug("连接未建立，%s 通知被丢弃", method)
            return
        self._loop.create_task(self._notify_async(method, params))

    async def _notify_async(self, method: str, params: Dict[str, Any]) -> None:
        if self._ws is None:
            return
        await self._send({"method": method, "params": params})

    def _settle(self, msg_id: str, msg: Dict[str, Any]) -> None:
        fut = self._pending.get(msg_id)
        if fut is None or fut.done():
            log.debug("收到无人认领的响应：%s", msg_id)
            return
        if "error" in msg:
            err = msg.get("error") or {}
            fut.set_exception(
                RuntimeError(
                    f"{err.get('code', 'ERROR')}: {err.get('message', '服务端未说明原因')}"
                )
            )
        else:
            fut.set_result(msg.get("result") or {})

    def _fail_pending(self, exc: BaseException) -> None:
        for fut in list(self._pending.values()):
            if not fut.done():
                fut.set_exception(exc)
        self._pending.clear()

    # ── 收尾 ────────────────────────────────────────────────────────────────

    async def disconnect(self) -> None:
        """发 `bye` 后干净下线，不再重连。"""
        self._closing = True
        ws = self._ws
        if ws is None:
            return
        try:
            await self._request("bye", None, 5.0)
        except Exception:  # noqa: BLE001 —— 道别失败就直接关
            pass
        await ws.close(_CLOSE_NORMAL)


# ─────────────────────────────────────────────────────────────────────────────
# 内部小工具
# ─────────────────────────────────────────────────────────────────────────────


@contextlib.asynccontextmanager
async def _null_async_context():
    yield


async def _call_handler(handler: Optional[Callable[..., Any]], input_: Any, ctx: ToolContext) -> Any:
    """调用工具的 handler。

    同步 handler **必须丢到线程里** —— 直接在 event loop 上跑会阻塞整条连接，
    同一时刻的 `state.get`（只有 500ms 预算）就会超时。
    """
    if handler is None:
        return None
    if inspect.iscoroutinefunction(handler):
        return await handler(input_, ctx)
    return await asyncio.to_thread(handler, input_, ctx)


async def _call_getter(getter: Callable[[], Any]) -> Any:
    """调用状态的 getter。理由同 `_call_handler`。"""
    if inspect.iscoroutinefunction(getter):
        return await getter()
    return await asyncio.to_thread(getter)


def _error_payload(exc: ToolError) -> Dict[str, str]:
    out = {"message": exc.message}
    if exc.code:
        out["code"] = exc.code
    return out


def _normalize_result(out: Any) -> Dict[str, Any]:
    """把 handler 的返回值转成协议上的 InvokeResult。

    `None` 和空串都表示「做完了，没什么可说的」—— 系统把空文本作为工具结果，
    界面上不显示任何内容。
    """
    if isinstance(out, ToolResult):
        payload: Dict[str, Any] = {"ok": True, "result": out.result or ""}
        if out.render is not None:
            payload["render"] = out.render
        return payload
    if out is None:
        return {"ok": True, "result": ""}
    if isinstance(out, str):
        return {"ok": True, "result": out}
    # 其它类型（dict / int / …）转成 JSON 文本给模型，总比丢掉好。
    return {"ok": True, "result": json.dumps(out, ensure_ascii=False, default=str)}
