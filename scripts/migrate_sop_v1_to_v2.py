#!/usr/bin/env python3
"""v1 sop.yaml → v2 迁移（只迁工具 / 策略 / 场景授权，不管节点与连线）。

用法：
    python3 scripts/migrate_sop_v1_to_v2.py <sop目录>

输入：<sop目录>/sop.yaml（apiVersion: 1）
输出（覆盖写）：
    <sop目录>/sop.yaml               v2 壳（mode_tools/requires 之类都不带）
    <sop目录>/tools/<名>.yaml         每个 lua 工具一个文件（来自 v1 `scripts`）
    <sop目录>/policies/<名>.yaml      每条策略一个文件（来自 v1 `policies`）
    <sop目录>/scenes/<mode名>.yaml    每个 mode 一个场景，只含 tools 授权；
                                       steps/entry 留空，由人工在 UI 上补。

不迁移：节点、连线、switch_mode/prune/scene 节点、entry。
"""

import os
import sys

import yaml

V2 = 2


def load(path):
    with open(path, encoding="utf-8") as f:
        return yaml.safe_load(f)


def build_tools(spec):
    """v1 scripts → v2 ToolSpec 列表。"""
    out = []
    for name, t in (spec.get("scripts") or {}).items():
        out.append({
            "apiVersion": V2,
            "name": name,
            "chinese_name": t.get("chinese_name", ""),
            "group": t.get("group", ""),
            "description": t.get("description", ""),
            "parameters": t.get("parameters") or {},
            "script": t.get("script", ""),
        })
    return out


def build_policies(spec):
    """v1 policies → v2 PolicySpec 列表。"""
    out = []
    for key, p in (spec.get("policies") or {}).items():
        name = p.get("name") or key
        out.append({
            "apiVersion": V2,
            "name": name,
            "tool": p["tool"],
            "chinese_name": p.get("chinese_name", ""),
            "description": p.get("description", ""),
            "kind": p["kind"],
            "script": p.get("script", ""),
            "cases": [
                {"params": c.get("params"), "expect": c.get("expect")}
                for c in (p.get("cases") or [])
            ],
        })
    return out


def build_scene(name, mode, top_tools):
    """一个 mode → 一个场景，只带工具授权，steps/entry 留空。"""
    tools = {}
    for tool, perm in (top_tools or {}).items():
        tools[tool] = {"auto_run": bool((perm or {}).get("auto_run")), "policies": []}

    for tool, ar in (mode.get("auto_run") or {}).items():
        g = tools.setdefault(tool, {"auto_run": False, "policies": []})
        g["auto_run"] = g["auto_run"] or bool(ar)

    for tool, names in (mode.get("policies") or {}).items():
        g = tools.setdefault(tool, {"auto_run": False, "policies": []})
        for n in names or []:
            if n not in g["policies"]:
                g["policies"].append(n)

    return {
        "apiVersion": V2,
        "name": name,
        "extends": [],
        "remove": [],
        "tools": tools,
        "policies": [],
        "entry": "00000000-0000-0000-0000-000000000001",
        "steps": [],
    }


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        yaml.safe_dump(data, f, allow_unicode=True, sort_keys=False,
                       default_flow_style=False)


def main():
    if len(sys.argv) != 2:
        print("用法: python3 scripts/migrate_sop_v1_to_v2.py <sop目录>")
        sys.exit(1)

    root = sys.argv[1].rstrip("/")
    src = os.path.join(root, "sop.yaml")
    if not os.path.isfile(src):
        print(f"找不到 {src}")
        sys.exit(1)

    spec = load(src)
    if spec.get("apiVersion") != 1:
        print(f"只迁移 apiVersion: 1，当前是 {spec.get('apiVersion')}")
        sys.exit(1)

    tools = build_tools(spec)
    policies = build_policies(spec)

    scenes = []
    used = {}
    for mid, mode in (spec.get("modes") or {}).items():
        name = mode.get("name") or mid
        if name in used:
            used[name] += 1
            name = f"{name}-{used[name]}"
        else:
            used[name] = 1
        scenes.append(build_scene(name, mode, spec.get("tools")))

    sop = {
        "apiVersion": V2,
        "name": spec["name"],
        "prompt": {"layout": (spec.get("prompt") or {}).get("layout", "")},
        "entry_scene": scenes[0]["name"] if scenes else "",
    }
    for key in ("title", "description", "version", "default_model"):
        if spec.get(key) is not None:
            sop[key] = spec[key]
    for key in ("meta_tools", "enable_invoke", "enable_request"):
        sop[key] = bool(spec.get(key))

    # 备份原 v1 壳
    bak = os.path.join(root, "sop.v1.yaml.bak")
    if not os.path.exists(bak):
        with open(src, encoding="utf-8") as f, open(bak, "w", encoding="utf-8") as g:
            g.write(f.read())

    write(src, sop)
    for t in tools:
        write(os.path.join(root, "tools", f"{t['name']}.yaml"), t)
    for p in policies:
        write(os.path.join(root, "policies", f"{p['name']}.yaml"), p)
    for s in scenes:
        write(os.path.join(root, "scenes", f"{s['name']}.yaml"), s)

    print(f"已迁移 {root}:")
    print(f"  sop.yaml（v2 壳，entry_scene 留空）")
    print(f"  tools/*.yaml（{len(tools)} 个工具）")
    print(f"  policies/*.yaml（{len(policies)} 条策略）")
    print(f"  scenes/*.yaml（{len(scenes)} 个场景，只有 tools 授权，steps/entry 待录）")
    print(f"  原 v1 壳已备份到 {bak}")


if __name__ == "__main__":
    main()
