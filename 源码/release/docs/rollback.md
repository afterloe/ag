# 回滚方案

## 什么时候回滚

- 校验脚本出现任何 FAIL；
- 新服启动后玩家数据明显缺失或异常；
- 前端/后端持续不可用，短时间内无法修复。

## 回滚步骤

1. 新服执行 `一键-停止Docker.bat`（或原生路径的 `一键-停止原生Windows.bat`），**不要执行 `docker compose down -v`**，那会删掉已还原的数据卷。
2. 开发机恢复旧服：
   ```bash
   cd /Users/afterloe/Downloads/ag/源码
   ./start.sh
   ```
   因为导出时用了 `--freeze`，旧库没有被改动，旧服会直接从导出前的状态继续。
3. 如果之前用了在线导出（未加 `--freeze`），旧库可能已有新写入。此时旧服仍是“更晚的状态”，可以直接恢复；新服上的任何测试写入都会丢弃，勿把新服数据回灌旧服。
4. 通知玩家重新访问旧服地址。

## 不要做的事

- 不要在新服上继续玩、继续测试后再回灌旧服，会产生分叉数据。
- 不要删除 `db/snapshot/` 里的任何 dump/RDB/manifest，它们是唯一可复查的证据。
- 不要在回滚后修改旧库的表结构历史（源码/db/migration）。

## 二次迁移

修复问题后重新开始：开发机重新 `export-snapshot.sh --freeze` → Windows 机重新 `一键-还原Docker.bat`。还原脚本用 `pg_restore --clean --if-exists`，可以重复执行。
