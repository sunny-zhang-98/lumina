#!/usr/bin/env python3
"""v1 sop.yaml → v2 迁移脚本（临时用）。

用法：
    python3 scripts/migrate_sop_v1_to_v2.py <sop目录>

会覆盖 <sop目录>/sop.yaml，并生成：
    <sop目录>/scenes/scene-N.yaml
    <sop目录>/packs/policies/<name>-policies.yaml（有策略时才生成）

迁移规则（有损）：
- 按 v1 的 scene 节点把单图切成多段，每段一个场景；
- switch_mode / scene / prune 节点删除；
- switch_mode 指向的 mode 权限并集进段内；
- 顶层 tools 白名单内联进每段 tools；
- 顶层 policies 导出成私有策略包 <name>-policies；
- 指向 scene 的边转成 {scene, node} 跨场景连接，指向 switch_mode 的边穿透到真实节点。

依赖：pyyaml
"""

import os
import sys

import yaml

V2 = 2


def load_spec(path):
    with open(path, encoding="utf-8") as f:
        return yaml.safe_load(f)


def scene_name(i):
    return f"scene-{i + 1}"


def mode_id_of(node):
    cfg = node.get("config") or {}
    for key in ("mode_id", "mode"):
        if key in cfg and isinstance(cfg[key], str):
            return cfg[key]
    return None


def segment(spec):
    """按 scene 节点切段，返回 [(nodes, set(mode_id)), ...]"""
    nodes = spec.get("nodes", [])
    default_mode = spec.get("default_mode")
    out = []
    cur = []
    current = {default_mode} if default_mode else set()
    seen = set(current)

    for n in nodes:
        t = n.get("type")
        if t == "scene":
            if cur:
                out.append((cur, set(seen)))
                cur = []
            seen = set(current)
        elif t == "switch_mode":
            mid = mode_id_of(n)
            if mid:
                current = {mid}
                seen.add(mid)
        elif t == "prune":
            continue
        else:
            cur.append(n)

    if cur:
        out.append((cur, seen))
    return out


def resolve_targets(uid, by_id, out, seen):
    """穿透 switch_mode，拿到它后面的真实节点 id"""
    if uid in seen:
        return
    seen.add(uid)
    n = by_id.get(uid)
    if n and n.get("type") == "switch_mode":
        for t in n.get("next", []):
            resolve_targets(t, by_id, out, seen)
    else:
        out.append(uid)


def merged_tools(spec, modes, pack_name):
    grants = {}
    for tool, perm in (spec.get("tools") or {}).items():
        grants[tool] = {"auto_run": bool(perm.get("auto_run")), "policies": []}

    modes_map = spec.get("modes") or {}
    for mid in modes:
        mode = modes_map.get(mid)
        if not mode:
            continue
        for tool, ar in (mode.get("auto_run") or {}).items():
            g = grants.setdefault(tool, {"auto_run": False, "policies": []})
            g["auto_run"] = g["auto_run"] or bool(ar)
        for tool, names in (mode.get("policies") or {}).items():
            g = grants.setdefault(tool, {"auto_run": False, "policies": []})
            for n in names:
                full = f"{pack_name}/{n}" if pack_name else n
                if full not in g["policies"]:
                    g["policies"].append(full)
    return grants


def convert_next(node, by_id, node_scene, scene_next):
    out = []
    for t in node.get("next", []):
        target = by_id.get(t)
        if target is None:
            out.append({"node": t})
            continue
        tt = target.get("type")
        if tt == "scene":
            for real in scene_next.get(t, []):
                out.append({"scene": node_scene.get(real), "node": real})
        elif tt == "switch_mode":
            resolved = []
            resolve_targets(t, by_id, resolved, set())
            for real in resolved:
                out.append({"node": real})
        else:
            out.append({"node": t})
    return out


def convert_node(n, by_id, node_scene, scene_next):
    t = n.get("type")
    if t not in ("user_talk", "send_command", "tool_call"):
        raise ValueError(f"无法迁移的节点类型: {t}（节点 {n.get('id')}）")
    out = {
        "id": n["id"],
        "type": t,
        "title": n.get("title", ""),
        "config": n.get("config") or {},
        "next": convert_next(n, by_id, node_scene, scene_next),
    }
    if n.get("position") is not None:
        out["position"] = n["position"]
    return out


def build_policy_pack(spec):
    policies = spec.get("policies") or {}
    if not policies:
        return None
    out = {}
    for key, p in policies.items():
        out[key] = {
            "kind": p["kind"],
            "tool": p["tool"],
            "name": p.get("name", ""),
            "script": p["script"],
            "cases": [
                {"params": c.get("params"), "expect": c.get("expect")}
                for c in (p.get("cases") or [])
            ],
        }
    return {
        "apiVersion": V2,
        "name": f"{spec['name']}-policies",
        "description": "从 v1 迁移",
        "extends": [],
        "remove": [],
        "policies": out,
    }


def migrate(spec):
    segments = segment(spec)

    node_scene = {}
    for i, (nodes, _) in enumerate(segments):
        name = scene_name(i)
        for n in nodes:
            node_scene[n["id"]] = name

    entry = spec.get("entry")
    if entry not in node_scene:
        raise ValueError("v1 entry 指向的节点不在任何段里（entry 是 scene/switch_mode/prune？）")

    by_id = {n["id"]: n for n in spec.get("nodes", [])}

    scene_next = {}
    for n in spec.get("nodes", []):
        if n.get("type") == "scene":
            resolved = []
            for t in n.get("next", []):
                resolve_targets(t, by_id, resolved, set())
            scene_next[n["id"]] = resolved

    pack = build_policy_pack(spec)
    pack_name = pack["name"] if pack else None

    scenes = []
    for i, (nodes, modes) in enumerate(segments):
        name = scene_name(i)
        scene = {
            "apiVersion": V2,
            "name": name,
            "uses": {
                "tools": [],
                "policies": [pack_name] if pack_name else [],
            },
            "tools": merged_tools(spec, modes, pack_name),
            "entry": nodes[0]["id"],
            "steps": [convert_node(n, by_id, node_scene, scene_next) for n in nodes],
        }
        scenes.append(scene)

    sop = {
        "apiVersion": V2,
        "name": spec["name"],
        "prompt": spec["prompt"],
        "entry_scene": node_scene[entry],
        "requires": {"tools": [], "policies": []},
        "scripts": spec.get("scripts") or {},
    }
    for key in ("title", "description", "default_model"):
        if spec.get(key) is not None:
            sop[key] = spec[key]
    for key in ("meta_tools", "enable_invoke", "enable_request"):
        sop[key] = bool(spec.get(key))

    return sop, scenes, pack


def write_yaml(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        yaml.safe_dump(
            data,
            f,
            allow_unicode=True,
            sort_keys=False,
            default_flow_style=False,
        )


def main():
    if len(sys.argv) != 2:
        print("用法: python3 scripts/migrate_sop_v1_to_v2.py <sop目录>")
        sys.exit(1)

    root = sys.argv[1].rstrip("/")
    src = os.path.join(root, "sop.yaml")
    if not os.path.isfile(src):
        print(f"找不到 {src}")
        sys.exit(1)

    spec = load_spec(src)
    if spec.get("apiVersion") != 1:
        print(f"只迁移 apiVersion: 1，当前是 {spec.get('apiVersion')}")
        sys.exit(1)

    sop, scenes, pack = migrate(spec)

    write_yaml(src, sop)
    for scene in scenes:
        write_yaml(os.path.join(root, "scenes", f"{scene['name']}.yaml"), scene)
    if pack:
        write_yaml(
            os.path.join(root, "packs", "policies", f"{pack['name']}.yaml"),
            pack,
        )

    print(f"已迁移 {root}:")
    print(f"  sop.yaml（v2 壳，入口 {sop['entry_scene']}）")
    for scene in scenes:
        print(f"  scenes/{scene['name']}.yaml（{len(scene['steps'])} 个节点）")
    if pack:
        print(f"  packs/policies/{pack['name']}.yaml（{len(pack['policies'])} 条策略）")


if __name__ == "__main__":
    main()
