#!/usr/bin/env python
# -*- coding: utf-8 -*-
"""
校验检查：把 Rust 源码里实际注册的路由与 assets/openapi.json 覆盖的路由做集合比对。

用法（在 rust-backend 根目录）：
    python tools/verify_routes.py            # 打印差异与统计，退出码 0=一致 1=有差异

原理：扫描 crates/ag-server/src/*.rs，抓取 `.route("<path>", <method chain>)`，
其中 method chain 里出现的 get/post/put/delete/patch 视为该路径注册的方法。
/ws/** 是 WebSocket 握手路由，不属于 OpenAPI 规范（HTTP 语义不足），单独排除并报告。
"""
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SRC = os.path.join(ROOT, "crates", "ag-server", "src")
SPEC = os.path.join(ROOT, "assets", "openapi.json")
METHODS = ("get", "post", "put", "delete", "patch")


def scan_source():
    """返回 {(method, path), ...}，来自所有 .rs 文件里的 .route(...) 调用。"""
    routes = set()
    for name in sorted(os.listdir(SRC)):
        if not name.endswith(".rs"):
            continue
        text = open(os.path.join(SRC, name), encoding="utf-8").read()
        for m in re.finditer(r'\.route\(\s*"([^"]+)"\s*,', text):
            path = m.group(1)
            # 从逗号之后取括号平衡的一段，找到该 route 的方法链
            i = m.end()
            depth = 1
            j = i
            while j < len(text) and depth > 0:
                if text[j] == "(":
                    depth += 1
                elif text[j] == ")":
                    depth -= 1
                j += 1
            chain = text[i:j]
            found = re.findall(r"\b(get|post|put|delete|patch)\s*\(", chain)
            if not found:
                print("! 无法识别方法: %s %s" % (name, path))
            for meth in set(m.lower() for m in found):
                routes.add((meth, path))
    return routes


def load_spec():
    with open(SPEC, encoding="utf-8") as f:
        spec = json.load(f)
    ops = {}
    for path, item in spec["paths"].items():
        for method, op in item.items():
            if method.lower() in METHODS:
                ops[(method.lower(), path)] = op
    return spec, ops


def main():
    src_all = scan_source()
    ws = {r for r in src_all if r[1].startswith("/ws")}
    src = src_all - ws
    spec, ops = load_spec()
    spec_set = set(ops)

    missing = sorted(src - spec_set)      # Rust 有、规范缺
    extra = sorted(spec_set - src)        # 规范有、Rust 无
    print("源码路由（不含 /ws）: %d" % len(src))
    print("规范 operation     : %d" % len(spec_set))
    print("路径去重           : %d" % len({p for _, p in spec_set}))
    print("排除的 WebSocket   : %s" % (", ".join("%s %s" % r for r in sorted(ws)) or "无"))
    if missing:
        print("\n[缺口] Rust 已注册但规范缺失:")
        for m, p in missing:
            print("  %-6s %s" % (m.upper(), p))
    if extra:
        print("\n[多余] 规范有但 Rust 未注册:")
        for m, p in extra:
            print("  %-6s %s" % (m.upper(), p))

    # operationId 唯一性 + $ref 悬空检查
    ids = [o.get("operationId") for o in ops.values()]
    dup = sorted({x for x in ids if ids.count(x) > 1})
    if dup:
        print("\n[错误] operationId 重复: %s" % ", ".join(dup))
    dangling = set()

    def walk(node):
        if isinstance(node, dict):
            ref = node.get("$ref")
            if isinstance(ref, str) and ref.startswith("#/"):
                cur = spec
                for part in ref[2:].split("/"):
                    cur = cur.get(part) if isinstance(cur, dict) else None
                if cur is None:
                    dangling.add(ref)
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    walk(spec)
    if dangling:
        print("\n[错误] 悬空 $ref: %s" % ", ".join(sorted(dangling)))

    # tag 计数
    counts = {}
    for o in ops.values():
        for t in o.get("tags", ["(无)"]):
            counts[t] = counts.get(t, 0) + 1
    order = [t["name"] for t in spec.get("tags", [])] + sorted(set(counts) - {t["name"] for t in spec.get("tags", [])})
    lines = []
    for t in order:
        if counts.get(t):
            lines.append("%s=%d" % (t, counts[t]))
    print("\n按 tag 计数: " + "  ".join(lines))

    ok = not (missing or extra or dup or dangling)
    print("\n结论: %s" % ("一致，规范覆盖全部 HTTP 路由" if ok else "存在差异，见上"))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
