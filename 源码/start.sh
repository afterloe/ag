#!/usr/bin/env bash
# 启动后端 + 前端
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
"$ROOT/start-backend.sh"
"$ROOT/start-frontend.sh"
echo
echo "前后端已启动：后端 http://127.0.0.1:8080  前端 http://127.0.0.1:5173"
