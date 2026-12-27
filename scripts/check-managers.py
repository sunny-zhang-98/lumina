#!/usr/bin/env python3
"""校验 doc/managers/*.yaml 的结构。

用法:
  python3 scripts/check-managers.py sop       # 只校验一个域
  python3 scripts/check-managers.py --all     # 校验所有域
  python3 scripts/check-managers.py           # 等价于 --all

校验规则（与 doc/managers/README.md 对齐）：
  - name 必须等于文件名
  - 必须字段：title / owner / description / interfaces / dependencies / files
  - files 必须是最后一个顶层键
  - files 四区齐全：core / storage / api / frontend
  - interfaces 三类为列表，必填字段齐全
  - dependencies 每项 type/name/usage 齐全，type 取值合法
"""

import sys
from pathlib import Path

import yaml

REQUIRED_TOP = ("title", "owner", "description", "interfaces", "dependencies", "files")
FILES_ZONES = ("core", "storage", "api", "frontend")
LEGAL_DEP_TYPES = {"module", "db", "file", "external"}

INTERFACE_REQUIRED = {
    "http": ("path", "desc"),
    "event": ("channel", "desc"),
    "rust": ("symbol", "desc"),
}


def check_one(path: Path) -> list[str]:
    mgr = path.stem
    errors: list[str] = []

    with open(path, encoding="utf-8") as fh:
        data = yaml.safe_load(fh)

    if not isinstance(data, dict):
        errors.append(f"{mgr}: 顶层必须是 map")
        return errors

    if data.get("name") != mgr:
        errors.append(f"{mgr}: name（{data.get('name')!r}）必须与文件名一致")

    for key in REQUIRED_TOP:
        if key not in data:
            errors.append(f"{mgr}: 缺少必须字段 {key}")

    keys = list(data.keys())
    if "files" in keys and keys[-1] != "files":
        errors.append(f"{mgr}: files 必须是最后一个顶层键")

    files = data.get("files")
    if isinstance(files, dict):
        for zone in FILES_ZONES:
            if zone not in files:
                errors.append(f"{mgr}: files 缺少分区 {zone}")
    else:
        errors.append(f"{mgr}: files 必须是 map")

    interfaces = data.get("interfaces")
    if isinstance(interfaces, dict):
        for cat, required in INTERFACE_REQUIRED.items():
            items = interfaces.get(cat)
            if items is None:
                continue
            if not isinstance(items, list):
                errors.append(f"{mgr}: interfaces.{cat} 必须是列表")
                continue
            for i, item in enumerate(items, 1):
                if not isinstance(item, dict):
                    errors.append(f"{mgr}: interfaces.{cat}[{i}] 必须是 map")
                    continue
                for field in required:
                    if not item.get(field):
                        errors.append(f"{mgr}: interfaces.{cat}[{i}] 缺少 {field}")
    else:
        errors.append(f"{mgr}: interfaces 必须是 map")

    deps = data.get("dependencies")
    if isinstance(deps, list):
        for i, dep in enumerate(deps, 1):
            if not isinstance(dep, dict):
                errors.append(f"{mgr}: dependencies[{i}] 必须是 map")
                continue
            for field in ("type", "name", "usage"):
                if not dep.get(field):
                    errors.append(f"{mgr}: dependencies[{i}] 缺少 {field}")
            if dep.get("type") not in LEGAL_DEP_TYPES:
                errors.append(f"{mgr}: dependencies[{i}].type 非法: {dep.get('type')!r}")
    else:
        errors.append(f"{mgr}: dependencies 必须是列表")

    return errors


def main() -> int:
    root = Path(__file__).resolve().parent.parent
    mgr_dir = root / "doc" / "managers"

    args = [a for a in sys.argv[1:] if a != "--all"]
    if not args:
        paths = sorted(mgr_dir.glob("*.yaml"))
    else:
        paths = [mgr_dir / f"{args[0]}.yaml"]

    if not paths:
        print("没有可校验的 manager 文件", file=sys.stderr)
        return 1

    all_errors: list[str] = []
    for path in paths:
        if not path.is_file():
            all_errors.append(f"{path.stem}: 文件不存在")
            continue
        all_errors.extend(check_one(path))

    if all_errors:
        print("✗ manager 校验失败:")
        for e in all_errors:
            print(f"  - {e}")
        return 1

    names = ", ".join(p.stem for p in paths)
    print(f"✓ manager 结构 OK: {names}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
