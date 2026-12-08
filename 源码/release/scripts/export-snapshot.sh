#!/usr/bin/env bash
# 在现有开发机导出生产迁移快照：PostgreSQL 全量 dump + Redis RDB + 校验清单。
# 用法：
#   ./scripts/export-snapshot.sh                 # 在线导出（不中断当前服务）
#   ./scripts/export-snapshot.sh --freeze        # 先停后端，冻结写入后导出（推荐正式割接使用）
#   ./scripts/export-snapshot.sh --freeze --no-restart
# 环境变量：PG_CONTAINER / REDIS_CONTAINER / AG_DB_USER / AG_DB_NAME
set -euo pipefail

RELEASE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SOURCE_ROOT="$(cd "$RELEASE_ROOT/.." && pwd)"
SNAPSHOT_DIR="$RELEASE_ROOT/db/snapshot"
PG_CONTAINER="${PG_CONTAINER:-ag-postgres-1}"
REDIS_CONTAINER="${REDIS_CONTAINER:-ag-redis-1}"
DB_USER="${AG_DB_USER:-ag}"
DB_NAME="${AG_DB_NAME:-aggame}"

FREEZE=0
RESTART_AFTER=0
for arg in "$@"; do
  case "$arg" in
    --freeze) FREEZE=1 ;;
    --no-restart) RESTART_AFTER=0 ;;
    --restart-after) RESTART_AFTER=1 ;;
    *) echo "未知参数：$arg" >&2; exit 2 ;;
  esac
done

mkdir -p "$SNAPSHOT_DIR"

BACKEND_STOPPED=0
restart_backend() {
  if [ "$BACKEND_STOPPED" -eq 1 ] && [ "$RESTART_AFTER" -eq 1 ]; then
    echo "[恢复] 重新启动旧后端..."
    "$SOURCE_ROOT/start-backend.sh" || true
  fi
}
trap restart_backend EXIT

if [ "$FREEZE" -eq 1 ]; then
  echo "[冻结] 停止旧后端，防止导出期间继续写入..."
  PID_FILE="$SOURCE_ROOT/.run/backend.pid"
  if [ -f "$PID_FILE" ]; then
    PID="$(cat "$PID_FILE" 2>/dev/null || true)"
    if [ -n "$PID" ] && kill -0 "$PID" >/dev/null 2>&1; then
      kill "$PID" >/dev/null 2>&1 || true
      BACKEND_STOPPED=1
      for _ in $(seq 1 30); do
        kill -0 "$PID" >/dev/null 2>&1 || break
        sleep 0.5
      done
      kill -9 "$PID" >/dev/null 2>&1 || true
    fi
  fi
  echo "[冻结] 后端已停止。机器人/玩家请求会失败，这是割接窗口内的预期行为。"
fi

for c in "$PG_CONTAINER" "$REDIS_CONTAINER"; do
  if ! docker ps --format '{{.Names}}' | grep -qx "$c"; then
    echo "容器未运行：$c" >&2
    exit 1
  fi
done

TS="$(date +%Y%m%d-%H%M%S)"
DUMP="$SNAPSHOT_DIR/aggame-$TS.dump"
RDB="$SNAPSHOT_DIR/dump-$TS.rdb"
MANIFEST="$SNAPSHOT_DIR/manifest-$TS.txt"

echo "[1/4] 导出 PostgreSQL ($DB_NAME)..."
docker exec "$PG_CONTAINER" pg_dump -U "$DB_USER" -d "$DB_NAME" -Fc > "$DUMP"
[ -s "$DUMP" ] || { echo "数据库导出为空" >&2; exit 1; }

echo "[2/4] 导出 Redis RDB..."
docker exec "$REDIS_CONTAINER" redis-cli SAVE >/dev/null
docker cp "$REDIS_CONTAINER:/data/dump.rdb" "$RDB" >/dev/null
[ -s "$RDB" ] || { echo "Redis RDB 导出为空" >&2; exit 1; }

echo "[3/4] 生成校验清单..."
sha256() {
  if command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
  else sha256sum "$1" | awk '{print $1}'; fi
}
{
  printf 'SNAPSHOT_ID=%s\n' "$TS"
  printf 'CREATED_AT=%s\n' "$(date '+%Y-%m-%d %H:%M:%S %z')"
  printf 'PG_DUMP=%s\n' "$(basename "$DUMP")"
  printf 'REDIS_RDB=%s\n' "$(basename "$RDB")"
  printf 'PG_SHA256=%s\n' "$(sha256 "$DUMP")"
  printf 'REDIS_SHA256=%s\n' "$(sha256 "$RDB")"
  printf 'FLYWAY_MAX=%s\n' "$(docker exec "$PG_CONTAINER" psql -U "$DB_USER" -d "$DB_NAME" -Atc 'SELECT version FROM flyway_schema_history ORDER BY installed_rank DESC LIMIT 1;')"
  printf 'REDIS.SETTLE_EXPEDITION=%s\n' "$(docker exec "$REDIS_CONTAINER" redis-cli ZCARD settle:expedition | tr -d '\r')"
  while IFS= read -r table; do
    [ -n "$table" ] || continue
    count="$(docker exec "$PG_CONTAINER" psql -U "$DB_USER" -d "$DB_NAME" -Atc "SELECT count(*) FROM \"$table\";")"
    printf 'TABLE.%s=%s\n' "$table" "$count"
  done < <(docker exec "$PG_CONTAINER" psql -U "$DB_USER" -d "$DB_NAME" -Atc "SELECT tablename FROM pg_tables WHERE schemaname='public' ORDER BY tablename;")
} > "$MANIFEST"
cp "$MANIFEST" "$SNAPSHOT_DIR/manifest.latest.txt"

echo "[4/4] 完成"
echo "  数据库: $DUMP"
echo "  Redis : $RDB"
echo "  清单  : $MANIFEST"
echo "把整个 release 文件夹复制到 Windows 生产机，按 README.md 的顺序还原。"
if [ "$BACKEND_STOPPED" -eq 1 ] && [ "$RESTART_AFTER" -eq 0 ]; then
  echo "注意：旧后端仍处于停止状态。确认新服可用后再手动启动旧服作为回滚备用。"
fi
