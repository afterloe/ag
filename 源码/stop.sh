#!/usr/bin/env bash
# 停止本地后端/前端；保留 PostgreSQL、Redis 容器
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN_DIR="$ROOT/.run"

kill_pidfile() {
  local name="$1" file="$2"
  if [ -f "$file" ]; then
    local pid
    pid="$(cat "$file" 2>/dev/null || true)"
    if [ -n "$pid" ] && kill -0 "$pid" >/dev/null 2>&1; then
      echo "停止 $name (pid $pid)"
      kill "$pid" >/dev/null 2>&1 || true
      for _ in $(seq 1 20); do
        kill -0 "$pid" >/dev/null 2>&1 || break
        sleep 0.2
      done
      kill -9 "$pid" >/dev/null 2>&1 || true
    fi
    rm -f "$file"
  fi
}

kill_port() {
  local name="$1" port="$2" pids
  pids="$(lsof -nP -tiTCP:"$port" -sTCP:LISTEN 2>/dev/null || true)"
  if [ -n "$pids" ]; then
    echo "停止占用 $port 的 $name (pid $pids)"
    kill $pids >/dev/null 2>&1 || true
    sleep 1
    pids="$(lsof -nP -tiTCP:"$port" -sTCP:LISTEN 2>/dev/null || true)"
    [ -z "$pids" ] || kill -9 $pids >/dev/null 2>&1 || true
  fi
}

kill_pidfile "后端" "$RUN_DIR/backend.pid"
kill_pidfile "前端" "$RUN_DIR/frontend.pid"

# 容器化部署（ag-backend / ag-frontend）：先移除容器再清理端口，避免 restart.sh 被容器映射挡住
for c in ag-backend ag-frontend; do
  if docker ps --format '{{.Names}}' 2>/dev/null | grep -qx "$c"; then
    echo "移除容器 $c"
    docker rm -f "$c" >/dev/null 2>&1 || true
  fi
done

kill_port "后端" 8080
kill_port "前端" 5173

echo "后端/前端已停止；PostgreSQL、Redis 仍保持运行。"
