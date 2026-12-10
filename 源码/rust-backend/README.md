# rust-backend（试验分支）

Java 后端（`源码/backend`）的 Rust 复刻试验，用于评估迁移收益。**不是替代品**：目前只覆盖只读主线 + 少数写接口。

## 结构

| crate | 作用 |
| --- | --- |
| `crates/ag-domain` | 战斗引擎逐位移植：`BattleEngine`（含阵法/技能/城墙/战损/回合日志）、`PhantomBattleEngine`，自带 48 位 LCG，与 Java 用同一 seed 产出同一战报；`fixtures/` 下 5 份 golden 用例与 Java 输出结构一致 |
| `crates/ag-server` | axum + sqlx 服务：JWT/RSA 验证码登录、城市与产速结算、地图、野地、公告、战报（含 PVP 脱敏）、排行榜战力 |

`CONTRACT.md` 是全部 Java 端点契约（58 组/含错误串与易踩坑点），移植时以此为准。

## 运行

```powershell
cd 源码/rust-backend
cargo build --release
$env:AG_DB_URL = "postgres://ag:ag123456@127.0.0.1:5432/aggame"
$env:AG_JWT_SECRET = "change-me-in-prod-32bytes-minimum!!"   # 与 Java 同密钥可直接复用前端 token
.\target\release\ag-server.exe                                # 默认监听 127.0.0.1:8081
```

配置默认读 `源码/backend/config/src/main/resources/config/`（troops/items/jewels/races…），
与 Java 共用同一套 JSON，改配置即改 Rust 行为。

## 与 Java 的对拍

`python E:\ag\.tmp\cmp_api.py /api/cities/9/detail`（Java 8080 vs Rust 8081，忽略 serverTime 等易变字段）。

已逐字段一致：`/api/cities`、`/api/cities/{id}/detail`(三城)、`/api/map/tiles`、`/api/map/cities`、
`/api/wildlands`（仅秒级懒结算噪声）、`/api/announcements`(+unread)、`/api/reports`(含 PVP 脱敏)、
`/api/leaderboard/power`。

实测（release，p50/本机）：`cities/9/detail` 20.3ms（Java 21.7ms）、`wildlands` 0.74ms（Java 32.7ms）、
`reports` 0.72ms（Java 33.4ms）；常驻内存 11MB（Java 进程 592MB）；二进制 4.6MB。

## 尚未移植（写接口）

建造/升级/降级/人口分配、城墙与城防、科技、阵法、军官、道具/珠宝、医院、
出征与野地采集/放弃/建城、寇、交易、签到、晋升、幻境、观战指挥、公告领取。
前端进入这些页面会报错——当前定位是“读页面试用”。

## 分支

`rust-backend` 从 `main` 拉出，保持独立可弃；确认收益后再决定合并或删除。
