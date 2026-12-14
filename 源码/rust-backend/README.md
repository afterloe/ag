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

> JWT 验签同时接受 `AG_JWT_SECRET` 与 Java 默认密钥 `change-me-in-prod-32bytes-minimum!!`（`auth.rs` 的
> `LEGACY_SECRET`）：已上线的 Java 服曾以默认密钥签发 token，双密钥保证切换后端时玩家不用重新登录。

### 部署到 8080（与 Java 二选一）

```powershell
cargo build --release
copy target\release\ag-server.exe E:\agprod\release\app\ag-server.exe   # 先 stop-app.ps1
powershell -File E:\agprod\start-app.ps1   # 无 exe 时自动回退 java -jar
```

生产脚本（`E:\agprod\start-app.ps1` / `stop-app.ps1` 与仓库 `源码/release/scripts/windows/*-native.ps1`）
都已支持 Rust 优先：读取 `config/.env.native` 的 `AG_DB_*` 拼 `AG_DB_URL`，强制 `AG_BIND=0.0.0.0:8080`，
`AG_CONFIG_DIR=release/app/config`，并把日志写到 `run/backend.log`/`run/backend.err.log`。
> `.env.native` 与 `.ps1` 必须保持 **ASCII 注释 + `UTF-8 BOM`**：Windows PowerShell 5.1 按 ANSI 读取，
> UTF-8 中文注释会吞掉行尾换行导致键被并进注释（`start-app.ps1` 曾因此解析失败）。

nginx（`E:\agprod\nginx-5173.conf`，`源码/release/config/nginx.native.conf`）已加 `location = /docs`
反代到 8080，`/api/` 本身已反代，所以 `https://<host>:5173/docs` 可直接打开 API 文档页。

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
`/api/reports`(含 PVP 脱敏)、`/api/leaderboard/power`。

实测（release，p50/本机）：`cities/9/detail` 20.3ms（Java 21.7ms）、`wildlands` 0.74ms（Java 32.7ms）、
`reports` 0.72ms（Java 33.4ms）；常驻内存 11MB（Java 进程 592MB）；二进制 7.7MB。

## 与 Java 的已知差异

1. **实时战斗**：与 Java 同构——抵达后 `FIGHTING` 入内存队列（同地块串行，占地排队 `QUEUED`），
   10s 准备后每 30s 推进一回合；`/api/reports/{id}/live` 返回引擎实时快照（`state`/`round`/`phase`），
   `/api/reports/{id}/command` 可实时指挥（默认 `ADVANCE`，下一回合生效并即时回写战报）。
   后台 `tick` 1s 一次（Java 为 5s 调度，行为等价）；进程重启按 Java 逻辑把 `FIGHTING` 重置为到点移动并重新入场，
   未结束战报的 `live` 标记为 `FINISHED`。
2. **WebSocket**：`/ws/report`、`/ws/notice` 已实现（长连接 + 战报 `{id,type}` 推送），但无观战回合推送；`/ws/notice` 目前只保活。
3. 采集资源仍留在驻军 `carrying.loot`（与 Java 同口径，返程才入城）；`found-city` 只插 `city` 行（Java 同）。
4. 道具 `use` 已改为单事务（已扣/回滚在事务内完成，与 Java `@Transactional` 对齐）。
5. `/api/health` 是 Rust 自加（Java 无），裸 JSON 不套信封。
6. **阵法接口**：Java 在玩家没有残卷/秘典时 `ItemMapper.countOf` 返回 null → 500；Rust 返回 0 正常展示（Java 侧已单独修，见 main 分支）。
7. `serde_json` 开启 `preserve_order`，响应字段顺序与 Java 一致（阵法/科技前提按配置出现序）。
8. 未匹配路由返回 HTTP 404 + `{code:1004,message:"接口不存在：path（请确认后端已部署最新版本）"}`，与 Java 一致。
9. **寇刷新**：已与 Java 同构——`KouRespawnTask` 每 5 分钟扫描 `next_respawn_at` 到期的寇（≤100/轮），
   按等级/沿海重抽兵力、军官、阵法、城防并满血（`next_respawn_at +2h`）；击破寇时清空快照并把重刷时间设为 2h 后。
   `KouWeeklyTask`（周三 08:00 UTC）删光全部寇、`status=4` 地块复位，再按「距城 ≤5 格 80% / 其余 10%」重建据点，
   与 Java 唯一偏差是阵法取 1~8（Java 每周任务 `nextInt(9)` 会写入越界 9）。运维手动重建：启动时带 `AG_KOU_WEEKLY_NOW=1`。
10. **野地掉级**：已与 Java 同构——`WildlandDecayService` 等价实现（`wildland::decay_due`，≥8 级 36h / ≥5 级 48h / 其余 72h，
    停机欠账逐级补齐、掉到 1 级清空），后台每 5 分钟跑一次（首次延迟 45s，limit 100）；征服无主野地时按当前等级写入
    `next_decay_at`（与 `TileMapper.updateStatus` 一致）。
11. **采集快照不会被运输/采集覆盖**：`doTransport` 卸货、`doCollect` 收走驻军资源时都保留驻军 `carrying.collect`
    （与 Java `writeCarrying(…, collect)` 一致）；`grantForCollect` 在 `startAt<=0` 时不写审计日志。
12. **错误文案**：3001 统一为「状态冲突: …」（`ErrorCode.STATE_CONFLICT`），野地三个 `@RequestBody(required = false)`
    接口在无 body / 无 `Content-Type` 时也可调用（`collect/start`、`collect/stop`、`found-city`）。
13. **域外黑洞实时战斗**：与 Java `LiveBattleService` 的 phantom 用法同构——`/api/phantom/start` 扣兵后只落
    `PENDING` + 快照，入独立竞技场（`arenaKey=reportId`，不占地块队列）；30s 准备后每 30s 推进一回合，
    每回合把 `commands_json/rounds_done` 落断点，`/api/reports/{id}/live` 可实时观战、`/command` 可指挥；
    结束后写 `phantom_battle.result/attacks/damage`，返程 10~30 分钟（`return_at`）到点由后台每 60s 还兵并发参与奖。
    `/api/expeditions/active` 合并 `phantom_battle` 行（`id=-battleId`、`type=9`、`phantom=true`、`status=FIGHTING/RETURNING`），
    指挥部因此能看到黑洞返程倒计时。进程重启按快照 + 指挥日志重放续战（无快照的 `PENDING` 标 `VOID` 走返程）。
    唯一 UI 口径偏差沿用 Java：`live.prepSeconds` 恒报 10（实际准备 30s，前端用 `nextRoundAt` 倒计时）。
14. **2026-12-14 玩法调整**：域外黑洞改为**每座城市每日 1 次**（`dailyAttempts` 在 `/status` 中返回玩家城市总数，
    `used` 为当日已出征城市数，`remaining = 总数 − used`）；行军/返程/黑洞中的部队**不消耗粮食**（只算城内驻军与
    野外驻军）；军官随军出征后在 `RETURNING/RETREATING` 即释放（仅 `MOVING/FIGHTING/ARRIVED` 视为繁忙）；
    城市中心新增「防御部署」（`/api/cities/{id}/guard`，按 1 侦查 / 2 掠夺 / 3 征服 存 `city_guard_plan` 的阵法与参战部队，
    未配置的兵种不出战，全空则按全部驻军 + 普通阵）；全服玩家已各发放阵法残卷（21）/阵法秘典（22）10 个。

## 差分审计（已收敛）

`E:\ag\.tmp\diff_all.py` 用生产库副本 `aggame_diff` 同时跑 Java(8081)/Rust(8082)，逐字段比对全部读接口：
31 个请求曾有差异，修完后**只剩 Java 自身 500 的 `/api/formations`**（6/7 玩家），其余全部一致。


## 分支

`rust-backend` 从 `main` 拉出；在 8080 与 Java 二选一运行（同一套库，双后端会争抢结算同一批 expedition）。

## API 文档

- `GET /api/openapi.json`：OpenAPI 3.0.3 规范，`info.title="AG 后端 API"`、`servers=[{url:"/"}]`。
  覆盖 `crates/ag-server/src` 里**全部 84 条 HTTP 操作（82 个路径）**——`main.rs` 直接注册的 28 条 + 各模块 `routes()` 合并的路由；
  `components.schemas` 含 139 个对象（`ApiEnvelope`/`ErrorEnvelope` + 全部业务对象与请求体），文件约 511 KB。
- `GET /docs`：**零外部依赖**的单文件文档页（`assets/docs.html`，约 33 KB，纯原生 JS，不引 CDN、无任何外链）。
  左侧按 tag 分组并可搜索，右侧展示 method/path、参数、请求体字段表与响应示例；顶部可填 Bearer Token；
  每个端点有 **Try it**，用同源 `fetch` 真实调用并显示状态码、信封 `code/message`、耗时与响应 JSON（可复制 cURL）。
  页面从 `/api/openapi.json` 拉取规范（同源优先），失败时显示原因并给出「重试」。
- 这两个路径已在 `main.rs` 的鉴权白名单里，无需登录。`assets/` 下的两个文件**尚未接线**，加上即可（路径按 `crates/ag-server/src/` 相对）：

```rust
.route("/api/openapi.json", get(openapi_spec))
.route("/docs", get(docs_page))

async fn openapi_spec() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json; charset=utf-8")],
     include_str!("../../../assets/openapi.json"))
}

async fn docs_page() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")],
     include_str!("../../../assets/docs.html"))
}
```

> `/docs` 与 `/api/openapi.json` 必须**同源**（文档页从同源拉规范）；改用 nginx/静态托管时把 `docs.html` 挂到同域同源即可。

### 重新生成 / 校验

```powershell
cd 源码/rust-backend
python tools\gen_openapi.py      # 生成 assets\openapi.json（OPS 表 + SCHEMAS）
python tools\verify_routes.py    # 扫源码 .route() 与规范比对：路径/方法缺口、operationId 重复、悬空 $ref
```

改动路由或字段后：在 `tools\gen_openapi.py` 的 `OPS` 表登记一行（method/path/tag/operationId/summary/params/body/data），
在 `tools\openapi_schemas.py` 的 `SCHEMAS` 里补/改 schema，再跑上面两条命令。`verify_routes.py` 退出码 0 即「规范覆盖全部 HTTP 路由」。

### 约定速查

- 信封：`{code,message,data,serverTime,configVersion}`，`code=0` 为成功；业务错误一律 **HTTP 200 + 信封**，只有未匹配路由返回 **HTTP 404 + `{code:1004}`**。
- 鉴权：除 `/api/auth/**`、`/api/health`、`/api/openapi.json`、`/docs`、`/ws/**` 外都需 `Authorization: Bearer <JWT>`（JWT 由 `/api/auth/login`、`/api/auth/register` 返回）。
- `/api/health` 返回**裸 JSON**（`{status,db,engine,configVersion,serverTime}`），不套信封。
- 错误码：规范按 Java 契约列全——1001 参数错误、1002 数量不合规、1004 接口/数据不存在、2001 资源不足、2002 人口不足、2003 装载/槽位不足、2004 产能已满、3001 状态冲突、3002 卡槽占用、3003 重复操作、3004 地块状态不满足、4001 未登录、4002 无权限、4003 操作频繁、5001 系统错误、5002 结算失败；Rust 当前实际产出 1001/1002/1004/2001/2002/2003/3001/3002/3004，其余按契约预留。
- `/ws/report`、`/ws/notice` 是 WebSocket 握手路由（长连接 + 战报推送），不纳入 OpenAPI。
