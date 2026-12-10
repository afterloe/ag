# 迁移执行清单

按顺序打勾，全部完成才算割接成功。

## A. 开发机（迁移前）

- [ ] 暂停会写库的机器人/定时任务（游戏内自动化脚本、automation）。
- [ ] `cd 源码/release && ./scripts/export-snapshot.sh --freeze`
- [ ] 记录 `db/snapshot/manifest.latest.txt` 中的 `SNAPSHOT_ID`、`PG_SHA256`、`REDIS_SHA256`。
- [ ] 确认 dump 与 RDB 文件时间戳一致。
- [ ] 旧后端保持停止，旧 PostgreSQL / Redis 容器**不要动**。

## B. Windows 生产机

- [ ] Docker Desktop 已安装、Linux 容器模式、WSL2/虚拟化已开启。
- [ ] release 完整复制到本机（含隐藏文件 `.env.example`）。
- [ ] `config\.env` 已配置，`AG_DB_PASS` / `AG_JWT_SECRET` 已填写。
- [ ] 防火墙只放行 80，5432/6379 未对外。
- [ ] 双击 `一键-还原Docker.bat`，无报错。
- [ ] 双击 `一键-校验Docker.bat`，输出 `失败 0 项`。
- [ ] 双击 `一键-启动Docker.bat`。
- [ ] 浏览器打开 `http://<生产机IP>/`，用已有账号登录。
- [ ] 抽查：城池资源/建筑等级、军官、科技、战报、排行榜、野地驻军与出征列表。
- [ ] 观察 10 分钟日志：`docker compose -f config\docker-compose.prod.yml logs -f backend`。

## C. 割接后

- [ ] 确认玩家数据无误后再恢复机器人/定时任务。
- [ ] 双击 `一键-备份Docker.bat` 做首份生产备份。
- [ ] 旧机保留至少 7 天，确认无回退需求再清理。
- [ ] 如更换过 `AG_JWT_SECRET`，通知玩家重新登录一次。

## 关键数字（以 manifest.latest.txt 为准）

| 项目 | 基线值 |
|---|---|
| player | 7 |
| city | 9 |
| tile | 10000 |
| expedition | 246 |
| battle_report | 194 |
| unit_order | 3274 |
| schema 版本 | V36（源码/db/migration） |
| Redis settle:expedition | 233 |
