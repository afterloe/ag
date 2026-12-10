# 战略游戏 · 源码骨架

> 对应《详细设计》21-工程分包图 / 25-API设计规范 / 26-前端设计。
> 当前为 **M1 可玩闭环**：注册登录、惰性资源结算、出征（负重/幂等/快照冻结/中途撤回）、寇 2h 重刷与每周重铺、WS 推送、实时战斗。军官/阵法/科技/交易/官职等按 M2~M4 里程碑增量补齐（TODO 标注处均引用了设计文档章节号）。

## 目录

```
源码/
├── rust-backend/     # Rust 后端（Cargo workspace）
│   ├── crates/ag-server   # HTTP/WS 接入、路由、后台调度（axum + tokio + sqlx）
│   ├── crates/ag-domain   # 战斗引擎与配置加载（纯逻辑，无 DB/框架依赖）
│   └── config/            # 静态策划数值 JSON（不进数据库）
├── db/migration/     # 数据库表结构历史 V1~V36（原 Flyway 脚本，现由人工/DBA 执行）
├── frontend/         # Vue3 + Vite + TS + Bootstrap 5 + Pinia
├── cocos-frontend/   # Cocos2d-html5 实验前端
├── release/          # 部署配置与运维脚本（不含构建产物）
├── skills/           # 自动化游玩技能包
└── docker-compose.yml
```

## 运行

### 方式一：Docker Compose（仅基础设施）

```bash
cd 源码
docker compose up -d
# PostgreSQL 5432（Redis 可选，仅保留历史容器定义，Rust 后端不依赖 Redis）
```

### 方式二：本地

```bash
# 1. 准备 PostgreSQL（可选 docker compose up -d）
# 2. 后端（表结构见 db/migration，已有库直接连）
cd rust-backend
cargo build --release
export AG_DB_URL="postgres://ag:ag123456@127.0.0.1:5432/aggame"
export AG_JWT_SECRET="dev-secret-please-change-32-bytes!"
export AG_CONFIG_DIR="config"
export AG_BIND="127.0.0.1:8080"
cargo run --release
# 3. 前端
cd ../frontend && npm install && npm run dev
```

Windows 原生生产部署见 `release/README.md` 与 `release/scripts/windows/`。

### 本机 Docker 20.10.x 兼容说明（已在本环境实测）

老版 Docker 默认 seccomp 拦截 `clone3`，glibc ≥2.34 的容器（postgres/redis）会报
`Operation not permitted` / `Cannot allocate memory`。处理方式（已在 docker-compose.yml 固化）：

1. postgres / redis 服务已加 `security_opt: [seccomp:unconfined]`；
2. Docker Hub 直连不可用时用 `docker.m.daocloud.io/library/<镜像>` 拉取后重命名。

升级 Docker Desktop 到 24+ 后可移除 seccomp 策略。

## 设计约束落地情况

| 设计要求 | 实现 |
|---|---|
| 统一响应 `{code,message,data,serverTime,configVersion}` | `crates/ag-server/src/error.rs`（含 404 兜底信封） |
| 错误码分段 1xxx~5xxx | `crates/ag-server/src/error.rs` |
| 出征/交易幂等键 | `expedition.idempotent_key UNIQUE` + `expedition.rs`（TC-API-002） |
| 快照冻结 | `expedition.composition_snapshot` JSONB + `BattleSnapshot` |
| 惰性结算同事务 | 事务内 `SELECT ... FOR UPDATE`（`calc.rs` 及各模块） |
| 负重校验 装载量−石油≥0 | `expedition.rs::march_calc`（TC-EXP-001/002） |
| 中途撤回 | `POST /api/expeditions/{id}/retreat`（28-决议2） |
| 寇 2h 重刷 + 四重随机 + 每周重铺 | `expedition.rs::respawn_due/respawn_one` + `main.rs` 5 分钟调度 |
| WS 推送只带 id | `main.rs::ws_keepalive`（广播战报 id/type） + `frontend/src/ws/socket.ts` |
| 实时战斗 10s/30s + 指挥 | `live.rs`（1 秒 tick、同地块排队、重启恢复） |
| 静态数值不进数据库 | `rust-backend/config/*.json`，版本号经 `configVersion` 下发 |
| 定时任务 | `main.rs` 内 tokio 后台任务（结算 5s / 实时战斗 1s / 寇重刷 5min / 野地衰减 5min） |

## 测试

```bash
cd rust-backend && cargo test --offline -p ag-domain   # 战斗引擎确定性/克制系数/平局边界/状态快照
```

发布前回归（41-运行维护设计 §5.3）：以 30-8级寇演练的快照+种子为黄金样本，Rust 侧用例在 `crates/ag-domain/tests` 与 `fixtures/`。
