#!/usr/bin/env bash
# 重启后端 + 前端
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
"$ROOT/stop.sh"
sleep 1
"$ROOT/start.sh"
