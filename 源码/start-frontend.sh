#!/usr/bin/env bash
# 启动本地前端 Vite（默认 0.0.0.0:5173）
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FRONTEND="$ROOT/frontend"
RUN_DIR="$ROOT/.run"
PID_FILE="$RUN_DIR/frontend.pid"
LOG_FILE="$RUN_DIR/frontend.log"
mkdir -p "$RUN_DIR"

if lsof -nP -tiTCP:5173 -sTCP:LISTEN >/dev/null 2>&1; then
  echo "前端已在 5173 运行，跳过启动。"
  exit 0
fi

# 非交互 shell（例如从 Finder/IDE 直接执行）通常不会加载 ~/.zshrc，
# 因此 npm 可能不在 PATH 中。依次探测常见的 Node 安装位置。
if ! command -v npm >/dev/null 2>&1; then
  node_bin_dirs=(
    "${NODE_BIN_DIR:-}"
    "$HOME/Library/Application Support/dsh-tauri/runtime/bin"
    "$HOME/.volta/bin"
    "/opt/homebrew/bin"
    "/usr/local/bin"
  )
  # nvm / fnm 的版本目录（取最新的一个）
  for d in "$HOME"/.nvm/versions/node/*/bin "$HOME"/.local/share/fnm/node-versions/*/installation/bin; do
    [ -d "$d" ] && node_bin_dirs+=("$d")
  done

  for d in "${node_bin_dirs[@]}"; do
    [ -n "$d" ] && [ -x "$d/npm" ] || continue
    export PATH="$d:$PATH"
    break
  done
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "找不到 npm。已尝试 DSH runtime、nvm、fnm、volta、Homebrew 和 /usr/local。" >&2
  echo "请安装 Node.js，或设置 NODE_BIN_DIR 指向包含 node/npm 的目录。" >&2
  exit 1
fi

NPM_BIN="$(command -v npm)"
echo "使用 npm：$NPM_BIN ($(node --version 2>/dev/null || echo 'node 版本未知'))"

cd "$FRONTEND"
if [ ! -d node_modules ]; then
  echo "首次运行，安装前端依赖..."
  "$NPM_BIN" ci
fi

echo "启动前端 Vite..."
nohup "$NPM_BIN" run dev -- --host 0.0.0.0 --port 5173 >"$LOG_FILE" 2>&1 &
echo $! >"$PID_FILE"

for _ in $(seq 1 60); do
  if curl -fsS http://127.0.0.1:5173/ >/dev/null 2>&1; then
    # npm 会再 fork 一个 vite 子进程；记录真正监听 5173 的 PID，stop.sh 才能准确停止。
    actual_pid="$(lsof -nP -tiTCP:5173 -sTCP:LISTEN 2>/dev/null | head -1 || true)"
    [ -z "$actual_pid" ] || echo "$actual_pid" >"$PID_FILE"
    echo "前端已启动：http://127.0.0.1:5173  (pid $(cat "$PID_FILE"))"
    echo "日志：$LOG_FILE"
    exit 0
  fi
  sleep 1
done

echo "前端 60 秒内未就绪，请查看日志：$LOG_FILE" >&2
exit 1
