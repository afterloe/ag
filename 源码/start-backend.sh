#!/usr/bin/env bash
# 启动本地后端（Rust ag-server）+ 确保 PostgreSQL / Redis 容器已启动
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUN_DIR="$ROOT/.run"
BIN="$ROOT/rust-backend/target/release/ag-server"
PID_FILE="$RUN_DIR/backend.pid"
LOG_FILE="$RUN_DIR/backend.log"
mkdir -p "$RUN_DIR"

ensure_container() {
  local name="$1"
  if docker ps --format '{{.Names}}' | grep -qx "$name"; then
    echo "  $name 已运行"
    return 0
  fi
  if docker ps -a --format '{{.Names}}' | grep -qx "$name"; then
    echo "  启动 $name"
    docker start "$name" >/dev/null
    return 0
  fi
  echo "  未找到 $name，尝试通过 docker compose 创建..."
  (cd "$ROOT" && COMPOSE_PROJECT_NAME=ag docker compose up -d postgres redis)
}

if lsof -nP -tiTCP:8080 -sTCP:LISTEN >/dev/null 2>&1; then
  echo "后端已在 8080 运行，跳过启动。"
  exit 0
fi

if [ ! -x "$BIN" ]; then
  echo "找不到后端二进制：$BIN" >&2
  echo "请先执行：cd $ROOT/rust-backend && cargo build --release" >&2
  exit 1
fi

echo "[1/2] 检查数据库与 Redis..."
ensure_container ag-postgres-1
ensure_container ag-redis-1

echo "[2/2] 启动后端..."
cd "$ROOT/rust-backend"
nohup env \
  AG_DB_URL="${AG_DB_URL:-postgres://ag:ag123456@127.0.0.1:5432/aggame}" \
  AG_JWT_SECRET="${AG_JWT_SECRET:-dev-secret-please-change-32-bytes!}" \
  AG_BIND=127.0.0.1:8080 \
  AG_CONFIG_DIR="$ROOT/rust-backend/config" \
  "$BIN" >"$LOG_FILE" 2>&1 &
echo $! >"$PID_FILE"

for _ in $(seq 1 60); do
  if curl -fsS http://127.0.0.1:8080/api/health >/dev/null 2>&1; then
    echo "后端已启动：http://127.0.0.1:8080  (pid $(cat "$PID_FILE"))"
    echo "日志：$LOG_FILE"
    exit 0
  fi
  sleep 1
done

echo "后端 60 秒内未就绪，请查看日志：$LOG_FILE" >&2
exit 1
