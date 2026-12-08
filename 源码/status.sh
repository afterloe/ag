#!/usr/bin/env bash
# 查看本地服务与数据库容器状态
set -u
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "== PostgreSQL / Redis =="
docker ps --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}' | grep -E 'ag-postgres-1|ag-redis-1|NAMES' || true

echo
echo "== 后端 8080 =="
if lsof -nP -tiTCP:8080 -sTCP:LISTEN >/dev/null 2>&1; then
  echo "运行中 (pid $(lsof -nP -tiTCP:8080 -sTCP:LISTEN | tr '\n' ' '))"
  curl -fsS -o /dev/null -w 'HTTP %{http_code}\n' http://127.0.0.1:8080/api/cities || true
else
  echo "未运行"
fi

echo
echo "== 前端 5173 =="
if lsof -nP -tiTCP:5173 -sTCP:LISTEN >/dev/null 2>&1; then
  echo "运行中 (pid $(lsof -nP -tiTCP:5173 -sTCP:LISTEN | tr '\n' ' '))"
  curl -fsS -o /dev/null -w 'HTTP %{http_code}\n' http://127.0.0.1:5173/ || true
else
  echo "未运行"
fi

echo
echo "日志目录：$ROOT/.run"
