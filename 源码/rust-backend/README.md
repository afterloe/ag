# rust-backend（Rust 后端分支）

Java 后端（`源码/backend`）的 Rust 复刻，前端 `源码/frontend` 可直接对接：**前端用到的 58 组 API 已全部实现**，
统一信封 `{code,message,data,serverTime,configVersion}`、JWT/RSA 验证码登录、错误码与文案均照 Java 契约。

## 结构

| crate | 作用 |
| --- | --- |
| `crates/ag-domain` | 战斗引擎逐位移植：`BattleEngine`（含阵法/技能/城墙/战损/回合日志）、`PhantomBattleEngine`，自带 48 位 LCG，与 Java 用同一 seed 产出同一战报；`fixtures/` 下 5 份 golden 用例与 Java 输出结构一致 |
| `crates/ag-server` | axum + sqlx 服务：认证、城市/内政/生产、地图、野地、出征、战报、战力榜、公告、科技、城防、阵法、军官、道具、珠宝、医院、交易、签到、晋升、种族、幻境 |

`CONTRACT.md` 是全部 Java 端点契约（58 组/含错误串与易踩坑点），移植时以此为准。

## 运行

```powershell
cd 源码/rust-backend
cargo build --release
$env:AG_DB_URL = "postgres://ag:ag123456@127.0.0.1:5432/aggame"
$env:AG_JWT_SECRET = "change-me-in-prod-32bytes-minimum!!"   # 与部署环境一致即可复用前端 token
$env:AG_BIND = "127.0.0.1:8081"                                # 默认 127.0.0.1:8081
$env:AG_CONFIG_DIR = "源码/backend/config/src/main/resources/config"   # 可选，默认按源码路径推断
.\target\release\ag-server.exe
```

配置默认读 `源码/backend/config/src/main/resources/config/`（troops/items/jewels/races…），
与 Java 共用同一套 JSON，改配置即改 Rust 行为。

## 接口覆盖（与前端 `src/api/game.ts` 一致）

- 认证：`/auth/captcha|public-key|register|login|logout`
- 城市：列表、`detail`、`tax`、建筑建造/升级/降级/工人、`storage-ratio`、市政中心升级
- 生产：`production`（视图/招募）、`rapid`、`reallocate`、`disband`、订单取消
- 地图/野地：`map/tiles`、`map/cities`、`wildlands`、采集开始/停止、放弃、建城
- 出征：`preview`、创建（1–8 型）、`active`、`retreat`
- 战报：列表、`live`、`command`
- 成长：科技、阵法（学习/指定学习/升级）、军官（军校/参谋部/招募/调动/市长/改名/道具/换技能/解雇）、
  道具（列表/队列/使用）、珠宝（列表/采集日志）、签到、晋升、种族、医院、城防、交易
- 其他：公告（列表/未读/已读/领取）、战力榜（power/official/me）、幻境（status/config/start/rank）、`health`

写接口已实测（测试账号全链路）：注册→登录→建造→升级→招兵→取消→重配→解散→城防建造/取消→
科技→军官招募/市长/改名→道具→签到→交易下单/撤单→幻想开战→出征（行军/结战/战报/返程/撤回）→公告已读。

## 与 Java 的对拍

`python E:\ag\.tmp\cmp_api.py /api/cities/9/detail`（Java 8080 vs Rust 8081，忽略 serverTime 等易变字段）。

已逐字段一致：`/api/cities`、`/api/cities/{id}/detail`(三城)、`/api/cities/{id}/production`、
`/api/map/tiles`、`/api/map/cities`、`/api/wildlands`（仅秒级懒结算噪声）、`/api/announcements`(+unread)、
`/api/reports`(含 PVP 脱敏)、`/api/leaderboard/power`、`/api/troops`。

实测（release，p50/本机）：`cities/9/detail` 20.3ms（Java 21.7ms）、`wildlands` 0.74ms（Java 32.7ms）、
`reports` 0.72ms（Java 33.4ms）；常驻内存 11MB（Java 进程 592MB）；二进制 7.7MB。

## 与 Java 的已知差异

1. **实时战斗**：Java 抵达后进 `FIGHTING`、按 10s 准备 + 30s/回合在内存推进；Rust 由后台任务每 5s 结算到点出征，
   一次算完，`reports/{id}/live` 直接返回 `FINISHED`，`reports/{id}/command` 固定 `{ok:false,reason:"战斗已结束或不存在"}`。
2. **WebSocket**：`/ws/report`、`/ws/notice` 已实现（长连接 + 战报 `{id,type}` 推送），但无观战回合推送；`/ws/notice` 目前只保活。
3. 采集资源仍留在驻军 `carrying.loot`（与 Java 同口径，返程才入城）；`found-city` 只插 `city` 行（Java 同）。
4. 道具 `use` 非单事务（效果先写、道具后扣），Java 为 `@Transactional`。
5. `/api/health` 是 Rust 自加（Java 无）；`/api/troops` 同为自加便利接口。
6. **阵法接口**：Java 在玩家没有残卷/秘典时 `ItemMapper.countOf` 返回 null → 500；Rust 返回 0 正常展示（Java 侧已单独修，见 main 分支）。
7. `serde_json` 开启 `preserve_order`，响应字段顺序与 Java 一致（阵法/科技前提按配置出现序）。
8. 未匹配路由返回 HTTP 404 + `{code:1004,message:"接口不存在：path（请确认后端已部署最新版本）"}`，与 Java 一致。

## 差分审计（已收敛）

`E:\ag\.tmp\diff_all.py` 用生产库副本 `aggame_diff` 同时跑 Java(8081)/Rust(8082)，逐字段比对全部读接口：
31 个请求曾有差异，修完后**只剩 Java 自身 500 的 `/api/formations`**（6/7 玩家），其余全部一致。


## 分支

`rust-backend` 从 `main` 拉出；在 8080 与 Java 二选一运行（同一套库，双后端会争抢结算同一批 expedition）。
