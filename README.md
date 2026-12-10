# 崛起Utrl

> 一款以 **世界地图 · 城市经营 · 出征掠夺** 为核心的浏览器策略游戏。
> 本仓库包含从规则设计到可运行代码的完整实现：43 章设计文档、Rust 后端、Vue 3 前端，以及可复现的部署配置。

![License](https://img.shields.io/badge/license-AGPL--3.0-blue)
![Rust](https://img.shields.io/badge/Rust-2021-orange)
![Axum](https://img.shields.io/badge/Axum-0.8-6DB33F)
![Vue](https://img.shields.io/badge/Vue-3-42B883)
![PostgreSQL](https://img.shields.io/badge/PostgreSQL-16-336791)

## 项目状态

当前为 **M1 可玩闭环**：注册登录、惰性资源结算、出征（负重校验 / 幂等 / 阵容快照冻结 / 中途撤回）、寇据点 2 小时重刷与每周重铺、WebSocket 战报推送、实时战斗（10 秒准备 + 每 30 秒一回合）。

军官、阵法、科技、交易、官职等模块按 M2~M4 增量补齐，代码中的 TODO 均回引设计文档章节号。

## 特点

- **设计先行**：业务规则、系统架构、数据库、测试用例共 43 章文档，代码与文档一一对应，改需求前先查 `详细设计/22-子系统功能分解与关联.md`。
- **战斗引擎无框架依赖**：`ag-domain` 只做纯逻辑，战斗结算可确定性重放，可独立压测与复用。
- **数值不进数据库**：策划数值以 JSON 放在 `源码/rust-backend/config`，随 `configVersion` 下发，改数值不用改表。
- **工程化取舍有据**：幂等键、快照冻结、同事务惰性结算、后台调度等关键约束都有对应的设计章节与测试用例。

## 技术栈

| 层 | 选型 |
|---|---|
| 后端 | Rust 2021 · axum 0.8 · tokio · sqlx 0.8 · serde_json |
| 数据 | PostgreSQL 16（JSONB 快照；表结构历史见 `源码/db/migration`） |
| 前端 | Vue 3 · TypeScript · Vite · Pinia · Vue Router · Bootstrap 5 |
| 实验前端 | Cocos2d-html5 |
| 运维 | Nginx · Docker Compose · PowerShell 启停脚本 |

## 架构

后端是一个 Cargo workspace，两个 crate，依赖方向单一：

```
ag-server   HTTP / WebSocket 接入 · 路由 · 后台调度（出征结算、寇重刷、野地衰减、实时战斗）
 └── ag-domain  战斗引擎 · 配置加载 · 纯逻辑（无 DB / 框架依赖）
```

请求链路：`ag-server` → `ag-domain`（只读配置与战斗计算）；`ag-domain` 不感知数据库与框架，战斗结果可确定性重放。

## 快速开始

前置：Rust（stable）、Node.js 18+、Docker（或本机 PostgreSQL 16）。

```bash
# 1. 启动基础设施（PostgreSQL）
cd 源码
docker compose up -d

# 2. 启动后端（表结构历史见 源码/db/migration，现有库直接连即可）
cd rust-backend
cargo build --release
# PowerShell 示例；bash 用 export 即可
$env:AG_DB_URL = "postgres://ag:ag123456@127.0.0.1:5432/aggame"
$env:AG_JWT_SECRET = "dev-secret-please-change-32-bytes!"
$env:AG_CONFIG_DIR = "config"
$env:AG_BIND = "127.0.0.1:8080"
cargo run --release

# 3. 启动前端
cd ../frontend
npm install
npm run dev
```

打开 <http://localhost:5173>，注册账号即可进入游戏。API 文档：后端启动后访问 <http://127.0.0.1:8080/docs>（OpenAPI 规范在 `/api/openapi.json`）。

> 老版本 Docker（20.10.x）默认 seccomp 会拦截 `clone3`，导致容器内 glibc 报 `Operation not permitted`。`docker-compose.yml` 已为 postgres / redis 加上 `seccomp:unconfined`，升级 Docker Desktop 24+ 后可移除。

## 配置

| 环境变量 | 默认值 | 说明 |
|---|---|---|
| `AG_DB_URL` | 无（必填） | PostgreSQL 连接串，如 `postgres://ag:***@127.0.0.1:5432/aggame` |
| `AG_BIND` | `127.0.0.1:8081` | 监听地址；生产用 `0.0.0.0:8080` |
| `AG_CONFIG_DIR` | `./config` | 策划数值 JSON 目录（10 个文件） |
| `AG_JWT_SECRET` | 开发占位串 | **生产必须替换**为 ≥32 字节随机串 |

生产部署使用 `源码/release/` 下的配置模板：复制 `config/.env.native.example` 为 `.env.native` 后填写，口令项均为 `CHANGE_ME_*` 占位。详见 `源码/release/README.md`。

## 测试

```bash
cd 源码/rust-backend
cargo test --offline -p ag-domain   # 战斗引擎确定性、克制系数、平局边界、幻境与实时战斗状态
```

发布前回归以 `详细设计/30-8级寇征服战斗演练.md` 的快照与种子为黄金样本（见 `41-运行维护设计` §5.3）；Rust 侧黄金用例在 `crates/ag-domain/tests` 与 `fixtures/`。

## 设计文档

文档入口：[`详细设计/00-总览与阅读指南.md`](详细设计/00-总览与阅读指南.md)

- **01~15** 业务规则：世界、资源、建筑、军官、兵种、战斗、科技、采集、珠宝官职、寇据点、战报、GM
- **20~29** 技术方案：架构、分包、技术选型、核心流程、API 规范、前端设计、里程碑、决议
- **30** 实战演练：8 级寇全流程逐回合推演，兼作平衡性基准
- **40~42** 落地设计：数据库 28 张表、运维、用户故事与约 70 条黑盒用例

根目录另保留三份源文档（`战略游戏完整设计文档.md`、`系统初步设计文档.md`、`8级寇征服战斗演练.md`），后续修订以 `详细设计/` 为准。

## 目录结构

```
.
├── 详细设计/                 # 43 章设计文档（分文件整理版）
├── 源码/
│   ├── rust-backend/         # Rust 后端（ag-server + ag-domain + config）
│   ├── db/migration/         # 数据库表结构历史 V1~V36
│   ├── frontend/             # Vue 3 主前端
│   ├── cocos-frontend/       # Cocos2d-html5 实验前端
│   ├── release/              # 部署配置、运维脚本（不含构建产物）
│   ├── skills/               # 自动化游玩技能包
│   └── docker-compose.yml
├── 战略游戏完整设计文档.md
├── 系统初步设计文档.md
├── 8级寇征服战斗演练.md
├── sim_kou.py               # 寇战斗数值模拟脚本
├── LICENSE
└── README.md
```

## 第三方组件

| 组件 | 许可证 |
|---|---|
| Cocos2d-html5（`cocos-frontend/public/engine`） | MIT |
| axum / tokio / sqlx / serde（Rust） | MIT / Apache-2.0 |
| Vue 3 / Vite / Pinia / Vue Router / Bootstrap 5 | MIT |
| PostgreSQL | PostgreSQL License |

仓库内图标与美术素材仅用于本项目演示。

## 许可证

[GNU Affero General Public License v3.0](LICENSE) © 2026 afterloeLau

AGPL-3.0 允许自由使用、修改与分发；若将修改后的版本作为网络服务提供，需同样以 AGPL-3.0 开放源代码。
