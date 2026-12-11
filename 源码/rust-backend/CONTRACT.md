# AG 后端 API 契约（Java → Rust 复刻基线）

来源（全部为仓库内实际代码，非推测）：

| 来源 | 路径 |
| --- | --- |
| 控制器 | `源码\backend\api\src\main\java\com\ag\api\controller\` |
| 鉴权 | `源码\backend\api\src\main\java\com\ag\api\JwtUtil.java`、`AuthInterceptor.java`、`WebMvcConfig.java`、`CurrentUser.java` |
| 统一响应/异常 | `源码\backend\common\src\main\java\com\ag\common\ApiResponse.java`、`BizException.java`、`ErrorCode.java`、`api\...\controller\GlobalExceptionHandler.java` |
| 业务/结算 | `源码\backend\application\src\main\java\com\ag\application\*` |
| MyBatis 行对象 | `源码\backend\infra\src\main\java\com\ag\infra\mapper\*` |
| 配置常量 | `源码\backend\config\src\main\java\com\ag\config\GameConfigHolder.java`（`CONFIG_VERSION = "0.1.6"`） |
| 前端契约 | `源码\frontend\src\api\game.ts`（TS 接口字段名为准） |

已存在一份 Rust 骨架：`源码\rust-backend\crates\ag-server\src\main.rs`（axum + sqlx，覆盖部分路由，见 §1）。

---

## 0. 全局约定

### 0.1 统一响应信封（所有 `/api/**`，含错误）

```jsonc
{
  "code": 0,                 // int；0=成功，其余见 0.2
  "message": "ok",           // string
  "data": null,              // T | null
  "serverTime": 1765000000000, // long，epoch millis，每次响应构造时 System.currentTimeMillis()
  "configVersion": "0.1.6"   // string，常量 GameConfigHolder.CONFIG_VERSION
}
```

- 成功：`code=0`，`message="ok"`（`ApiResponse.ok`，ApiResponse.java:26-28）。
- 业务失败：**HTTP 200** + `code!=0` + `data=null`（GlobalExceptionHandler.java:17-19）。
- 字段顺序固定为 `code,message,data,serverTime,configVersion`（Java 字段声明序，Jackson 默认按声明序输出）。

### 0.2 错误码（`com.ag.common.ErrorCode`）

| code | 枚举 | 枚举 message | HTTP |
| --- | --- | --- | --- |
| 1001 | PARAM_INVALID | `参数错误` | 200 |
| 1002 | PARAM_AMOUNT_INVALID | `数量不符合规则` | 200 |
| 1004 | （仅 NoResourceFound 用字面量） | `接口不存在：<path>（请确认后端已部署最新版本）` | **404** |
| 2001 | RESOURCE_SHORTAGE | `资源不足` | 200 |
| 2002 | POPULATION_SHORTAGE | `人口不足` | 200 |
| 2003 | LOAD_EXCEEDED | `装载量不足（负重-石油<0）` | 200 |
| 2004 | QUEUE_FULL | `产能已满，不能招兵` | 200 |
| 3001 | STATE_CONFLICT | `状态冲突` | 200 |
| 3002 | SLOT_OCCUPIED | `卡槽/槽位已占用` | 200 |
| 3003 | DUPLICATE_OPERATION | `重复操作（幂等冲突）` | 200 |
| 3004 | TILE_OCCUPIED | `目标地块状态不满足` | 200 |
| 4001 | UNAUTHORIZED | `未登录` | 200 |
| 4002 | FORBIDDEN | `无权限` | 200 |
| 4003 | RATE_LIMITED | `操作过于频繁` | 200 |
| 5001 | SYSTEM_ERROR | `系统错误` | **500** |
| 5002 | SETTLE_ERROR | `结算失败` | 200（未被 handler 单独处理时走 5001） |

**message 拼接规则**（BizException.java:8-16）：
- `new BizException(code)` → `message = 枚举 message`
- `new BizException(code, detail)` → `message = 枚举 message + ": " + detail`

例：登录密码错 → `4001 / "未登录: 账号或密码错误"`；令牌无效 → `4001 / "未登录: token 无效"`（JwtUtil.java:45）。

其它 handler：
- `MethodArgumentNotValidException` → HTTP 200，`code=1001`，`message="参数错误"`（GlobalExceptionHandler.java:22-25）。
- 未匹配路由 → HTTP 404，`code=1004`，`message="接口不存在：" + resourcePath + "（请确认后端已部署最新版本）"`（:29-34）。
- 其它 `Exception` → HTTP **500**，`code=5001`，`message="系统错误"`（:38-43）。**注意**：Jackson 反序列化失败、`((Number)null).intValue()` 的 NPE 都落在这里，不是 4xx。

### 0.3 鉴权

- 拦截范围：`addPathPatterns("/api/**")`，排除 `/api/auth/**` 与 `/ws/**`（WebMvcConfig.java:18-22）。
- 请求头：`Authorization: Bearer <jwt>`；`OPTIONS` 直接放行；头缺失或不以 `"Bearer "` 开头 → `BizException(UNAUTHORIZED)` → `4001 / "未登录"`（AuthInterceptor.java:22-30）。
- JWT（JwtUtil.java）：
  - 算法：HMAC-SHA（jjwt `signWith(key())`，32+ 字节密钥 → **HS256**），`Keys.hmacShaKeyFor(secret.getBytes(UTF_8))`。
  - claims：`sub = "player:<playerId>"`、`jti`（UUID，`AuthService.newJti()`）、`iat`、`exp = iat + ttlHours*3600_000`。
  - lifetime：`ag.jwt.ttl-hours`，默认 **72** 小时。
  - secret：`ag.jwt.secret` = 环境变量 **`AG_JWT_SECRET`**，默认 `change-me-in-prod-32bytes-minimum!!`（application.yml）。
  - 校验失败（过期/签名错/格式错）→ `4001 / "未登录: token 无效"`。
- `/api/auth/logout` 只清 ThreadLocal，**无服务端吊销**（AuthController.java:88-93）。
- 所有"已登录"接口在 controller 首行 `CurrentUser.get()`，未取到即 4001（CurrentUser.java:12-17）。

### 0.4 数值/格式约定

- 时间：**除下列例外，全部 epoch millis（number）**。后端把 `OffsetDateTime` 手工 `toInstant().toEpochMilli()`。
  - 例外 1：野地 `nextDecayAt` 直接下发 `OffsetDateTime` 字段（`/api/wildlands`），Jackson 默认序列化为 ISO-8601 字符串（如 `"2026-12-11T10:00:00+08:00"`）。
  - 例外 2：签到 `today`/`lastSignDate` 是 `LocalDate.toString()` → `"yyyy-MM-dd"`。
  - 例外 3：战报 `createdAt` 为 null 时给 `0`。
- 资源：`long`。百分比类字段：整数（如 `ratePct:10`、`wild.food:125` 表示 +25%？见 §3.2 —— 实际是 `Math.round(x*100)`，即百分点整数）。
- `configVersion`：常量 `"0.1.6"`，不随请求变化，也无 buildTime / version 字段。
- `serverTime`：每次响应 ms。
- 下划线→驼峰：MyBatis `map-underscore-to-camel-case: true`，行对象直接序列化时字段为驼峰（`ownerCityId` 等）。少数例外见 §5.1（`unittype`/`unitcount`）。

---

## 1. `/api/health`

**结论：Java 后端不存在该端点。** 全仓检索证据：
- `源码\backend` 全量 `*.java` 检索 `health` / `buildTime` / `version` 路由：仅 `BootApplication.java:27` 注释提到 "healthcheck 观察 configVersion"，无任何 `@GetMapping`/`@RequestMapping` 命中；无 actuator 依赖。
- 全仓 `*.ts/*.js/*.vue/*.html/*.md/*.yml/*.properties` 检索 `health`、`api/health`：0 命中于前端调用（仅 `release\config\docker-compose.prod.yml` 的 postgres/redis `healthcheck`）。
- 前端 `game.ts` 无 health 调用。
- 因此请求体/响应字段 `status, configVersion, buildTime, version` **在本 Java 快照中无权威来源**：`buildTime`、`version` 全仓 0 命中。

现存 Rust 骨架已自行定义（`源码\rust-backend\crates\ag-server\src\main.rs`）：

```rust
// main.rs: .route("/api/health", get(health))
async fn health(State(state): State<Ctx>) -> Json<Value> {
    let db_ok = sqlx::query("SELECT 1").fetch_one(&state.pool).await.is_ok();
    Json(json!({
        "status": if db_ok { "UP" } else { "DEGRADED" },
        "db": db_ok,
        "engine": "rust",
        "configVersion": CONFIG_VERSION,
        "serverTime": chrono::Utc::now().timestamp_millis(),
    }))
}
```

即：`{ status: "UP"|"DEGRADED", db: bool, engine: "rust", configVersion: string, serverTime: long }`，且**不包 ApiResponse 信封**（裸 JSON），`/api/health` 也未被鉴权拦截器覆盖（无拦截器概念）。

> **UNKNOWN**：`buildTime` / `version` 字段无来源。若要保留，需产品侧定义；建议 `version` 取 `CONFIG_VERSION`、`buildTime` 取构建期环境变量（当前不存在）。

---

## 2. `/api/auth/*`（全部免鉴权）

### 2.1 `GET /api/auth/captcha`

Auth: no
Query/Body: 无。

```ts
data: {
  id: string;        // 32 位无连字符 UUID
  bg: string;        // data:image/svg+xml;base64,...（320x180 底图）
  piece: string;     // data:image/svg+xml;base64,...（64x64 滑块图）
  expiresIn: number; // 120（秒）
}
```

语义（CaptchaService.java）：
- 目标缺口位置 `target = 15 + rand(71)`，即 **15..85 的百分比**；`gapX = round(target/100 * (320-64))`。
- 一次性：`verify` 时 `challenges.remove(id)`；TTL 120s，过期即失败。
- 校验：`abs(target - offset) <= 4.5`（offset 为 0..100 百分比，0=最左，100=最右）。
- 服务端内存 `ConcurrentHashMap`，重启即失效（多实例不共享）。

### 2.2 `GET /api/auth/public-key`

Auth: no

```ts
data: {
  algorithm: string;  // 固定 "RSA-OAEP-256"
  publicKey: string;  // base64(DER SubjectPublicKeyInfo)，2048-bit RSA
  modulus: string;    // base64(BigInteger.toByteArray())，含符号位前导 0
  exponent: string;   // base64(BigInteger.toByteArray()) → "AQAB"
}
```

- 密钥对进程启动时内存生成，不落盘（PasswordCipherService.java:26-34）；**多实例/重启后旧公钥失效**。
- 前端 `game.ts` 的 `PasswordKeyResponse` 只声明 `algorithm`/`publicKey`（modulus/exponent 为后端额外字段）。
- 解密参数：`RSA/ECB/OAEPWithSHA-256AndMGF1Padding`，`OAEPParameterSpec("SHA-256","MGF1",MGF1ParameterSpec.SHA-256,PSource.PSpecified.DEFAULT)`（:55-58）。

### 2.3 `POST /api/auth/register`

Auth: no
Body（`@RequestBody Map<String,String>`，Jackson 会把数字值强制转字符串）：

```ts
{
  username: string;        // 长度 >= 3，否则 1001 "参数错误"（无 detail）
  passwordCipher: string;  // base64(RSA-OAEP 密文)，解密失败 → 1001 "参数错误: 登录失败，请重试"
  cityName?: string;       // 缺省 "新城"
  troopAbbr?: string;      // 缺省 "部"
  captchaId: string;
  captchaOffset: string;   // 形如 "42.5"，服务端 Double.parseDouble
}
```

```ts
data: { playerId: number; token: string }
```

服务端行为：滑块的校验 → 解密密码 → `username>=3 && password>=6` → 用户名唯一 → 随机无主平原建城（`tile.status=1,terrain=1`）→ 发放注册礼包（同事务）→ 签发 JWT。

错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 滑块验证失败，请重新拖动验证` |
| 1001 | `参数错误: 登录失败，请重试`（cipher 为空/解密失败） |
| 1001 | `参数错误`（用户名<3 或密码<6） |
| 3001 | `状态冲突: 账号已存在` |
| 3001 | `状态冲突: 无可用出生平原` |

### 2.4 `POST /api/auth/login`

Auth: no
Body：`{ username: string; passwordCipher: string; captchaId: string; captchaOffset: string }`
data：`{ playerId: number; token: string }`

错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 滑块验证失败，请重新拖动验证` |
| 1001 | `参数错误: 登录失败，请重试` |
| 4001 | `未登录: 账号或密码错误` |

注：用户名不存在与密码错**同一条消息**；BCrypt 校验。

### 2.5 `POST /api/auth/logout`

Auth: 不需要（在 `/api/auth/**` 排除列表内），但实现只 `CurrentUser.clear()`。
Body: 无。data: `null`。无错误。前端丢弃 token 即可；服务端不吊销。

---

## 3. 城市

### 3.1 `GET /api/cities`

Auth: yes。Query: 无。

```ts
data: Array<{
  id: number;
  name: string;
  tileId: number;
  tileX: number;
  tileY: number;
  townhallLevel: number;
  factoryLevel: number;  // max level of building_type=11（兵工厂），无则 0
  labLevel: number;      // max level of building_type=19（科研中心），无则 0
}>
```
副作用：每个城市先做惰性结算（`settleAndLoad`）再返回资源。无业务错误（除 4001）。

### 3.2 `GET /api/cities/{id}/detail`

Auth: yes。Path: `id` = cityId。

顶层（BuildingService.baseCityDto，BuildingService.java:577-648 + detail 追加）：

```ts
data: {
  id: number;
  name: string;
  tileId: number;
  tileX: number;
  tileY: number;
  townhallLevel: number;
  taxRate: number;                 // 0/5/10/15/20/25
  resources: { food: number; stone: number; oil: number; rare: number; gold: number };
  caps:      { food: number; stone: number; oil: number; rare: number; gold: number };
  rates: {
    food: number;            // 净产（满仓时 <=0，见下）
    stone: number; oil: number; rare: number;
    gold: number;            // goldRate - officerGold
    foodProduce: number;     // 毛产
    foodConsumption: number; // 毛耗
  };
  ratesDetail: {
    base:   { food: number; stone: number; oil: number; rare: number };
    mayorFactor: number;
    tech:   { food: number; stone: number; oil: number; rare: number };
    wild:   { food: number; stone: number; oil: number; rare: number }; // round(mult*100)
    raceFactor: number;
    raceName: string;        // 未选种族为 ""
    atCap:  { food: boolean; stone: boolean; oil: boolean; rare: boolean; gold: boolean };
    storageTech: number;
    foodConsume: number;
    popFood: number;
    cityGarrisonFood: number;
    cityGarrisonUnits: any;    // 结构见下"UNKNOWN"
    trainingQueue: any;        // 结构见下"UNKNOWN"
    fieldGarrisonFood: number;
    fieldGarrisonUnits: any;   // 结构见下"UNKNOWN"
    officerGold: number;
  };
  population: number;
  workingPop: number;
  idlePop: number;
  laborRatio: number;      // double
  storeFoodPct: number; storeStonePct: number; storeOilPct: number; storeRarePct: number;
  popCap: number;
  popGrowthPct: number;    // 10 + [10,5,0,-5,-10,-15][taxRate/5]
  wallBroken: boolean;
  buildings: BuildingInfo[];   // §3.2.1
  townhall: TownhallInfo;      // §3.2.2
  slots: { free: { used: number; total: 36 }; res: { used: number; total: 8 + townhallLevel*4 } };
  buildSlots: { used: number; total: number; base: number; boost: number; boostUntil: number|null };
  buildable: BuildableInfo[];  // §3.2.3
}
```

`rates` 与 `ratesDetail` 的精确口径（BuildingService.java:586-635）：
- `stone/oil/rare/gold` = 当前已达 cap 时 `0`，否则 `prod.*Rate`（`capped()`）。
- `food`：若 `food >= foodCap` → `min(0, foodRate-foodConsumption)`；否则 `>=0` 时 `min(raw, cap-food)`，负值原样。
- `gold` = `capped(gold) - officerGold`；`atCap.*` 用 `>=`。
- `liquor` 类无；`workerDelta` 升级恒 0（升级不花人口）。

`ratesDetail.cityGarrisonUnits / trainingQueue / fieldGarrisonUnits` 的元素结构：**UNKNOWN**（由 `ProductionCalculator.Production` 提供，元素为 tuple/record，未被 TS 声明；Rust 骨架里已自行定义为 `{unitType,name,count,food}` / `{unitType,name,count,finishAt}`）。查找位置：`application\src\main\java\com\ag\application\ProductionCalculator.java`（未逐字段核对）。

错误：`4002 无权限`（城市不属于当前玩家）。

#### 3.2.1 `BuildingInfo`

```ts
{
  id: number;
  type: number;            // building type id
  name: string;
  kind: "townhall"|"res"|"free"|"wall"|...;  // 来自配置
  desc: string;
  level: number;
  workPop: number;         // res: workerBase + workerPer*(level-1)；其它: b.workPop
  // res 专属：
  neededPop?: number;      // == workPop
  fullRate?: number;       // round((rateBase + ratePer*(level-1)) * resourceRateFactor(level))
  nextFullRate?: number;   // level<10 时按 level+1 计算
  rate?: number;           // round(fullRate * laborRatio)
  // 所有 kind 都带 6 个配置原值：
  rateBase: number; ratePer: number; capBase: number; capPer: number;
  workerBase: number; workerPer: number;
  // 正在升级时（二选一）：
  upgradingTo?: number;
  finishAt?: number;       // ms
  // 未在升级时（preview，二选一）：
  nextCost?: { food:number; stone:number; oil:number; rare:number };  // 满级为 null
  raceBuildCostMult?: number;
  nextTimeSec?: number;    // 满级为 0
  reason?: string|null;    // 满级 "已达到最高等级"；或等级依赖提示
}
```

#### 3.2.2 `TownhallInfo`

```ts
// 升级中：
{ level: number; upgradingTo: number; finishAt: number }
// 空闲：
{ level: number; nextCost: {...}|null; raceBuildCostMult: number; nextTimeSec: number; reason: string|null; canUpgrade: boolean }
```

`canUpgrade = reason == null`。

#### 3.2.3 `BuildableInfo`（每个非 townhall 建筑一行）

```ts
{
  type: number;
  name: string;
  kind: string;
  desc: string;
  cost: { food:number; stone:number; oil:number; rare:number }; // 已乘种族折扣 + 0.6*1.25（城墙为 1.25）
  raceBuildCostMult: number;
  timeSec: number;      // 0.6*1.25*baseTime（城墙 375）
  workerNeed: number;   // def.workerBase
  canBuild: boolean;    // reason == null
  reason: string|null;
}
```

`reason` 取值（BuildingService.buildBlockReason）：
- res 且槽满：`资源地块已满（N 块）`
- free 且 36 格满：`自由地块已满（36 块）`；同类达上限：`<name> 达到可建数量上限（N）`
- 船坞：需要 2 格内有海 + 重工业科技（`shipyardTechReason`）
- 医院：市政中心≥2、轻工业(9)≥3、住宅(2)≥2 且 ≥2 级
- wall 且已有城墙：`城墙已建造`

### 3.3 `POST /api/cities/{id}/tax`

Auth: yes。Body：`{ taxRate: number }`（0/5/10/15/20/25）

```ts
data: {
  id: number;
  taxRate: number;
  goldPerHour: number;   // 1000 * taxRate / 100（整数除法）
  popGrowthPct: number;  // 10 + [10,5,0,-5,-10,-15][taxRate/5]
}
```
错误：`4002 无权限`；`1002 数量不符合规则: 税率档位为 0/5/10/15/20/25`（CityService.java:47-49）。

---

## 4. `/api/cities/{id}/buildings*`

前缀 `BuildingController`（`@RequestMapping("/api/cities/{id}")`）。所有接口 Auth: yes，`id`=cityId；非本城玩家 → `4002 无权限`。

### 4.1 `POST /api/cities/{id}/buildings`
Body：`{ buildingType: number }`

```ts
data: { finishAt: number }   // ms
```
错误（按触发顺序）：
| code | message |
| --- | --- |
| 3002 | `卡槽/槽位已占用: 建筑卡槽已满（N 个施工队），等待其中一个完工后再操作` |
| 1001 | `参数错误: 市政中心随城市创建，不可新建` |
| 3002 | `卡槽/槽位已占用: <buildBlockReason>`（见 §3.2.3） |
| 3002 | `卡槽/槽位已占用: 该分区没有空闲地块，无法建造` |
| 2001 | `资源不足`（无 detail） |
| 2002 | `人口不足: 空闲人口不足（需 N）`（当前恒不触发，因为 workerDelta=0） |

### 4.2 `POST /api/cities/{id}/buildings/{buildingId}/upgrade`

Body: 无。`data: { finishAt: number }`
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 建筑不存在`（不属于该城） |
| 3002 | `卡槽/槽位已占用: 该建筑升级进行中` |
| 3001 | `状态冲突: 城墙已达 11 级上限` / `状态冲突: 建筑已达 10 级上限` |
| 3001 | `状态冲突: <shipyardTechReason>`（船坞科技不足） |
| 3001 | `状态冲突: 升 N 级需要市政中心 ≥ M 级`（res/house 且 townhall < max(1,target-1)） |
| 3002 | `卡槽/槽位已占用: 建筑卡槽已满（…）` |
| 2001 | `资源不足` |

### 4.3 `POST /api/cities/{id}/buildings/{buildingId}/downgrade`

Body: 无。

```ts
data: {
  id: number;
  name: string;
  level: number;        // 目标等级（降到 0 时也返回 0）
  demolished: boolean;
  message: string;      // "<name> 已拆除，地块已释放" | "<name> 已降级到 N 级"
}
```
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 建筑不存在` |
| 3001 | `状态冲突: 市政中心不能降级或拆除` |
| 3002 | `卡槽/槽位已占用: 该建筑升级进行中，完工后再操作` |
| 3001 | `状态冲突: 建筑尚未完成，不能降级`（level<=0） |
| 3002 | `卡槽/槽位已占用: 该兵工厂还有训练队列，请等完成或取消后再拆除` |

降级**不返还**资源。

### 4.4 `POST /api/cities/{id}/buildings/{buildingId}/workers`

Body：`{ workPop: number }`
**恒失败**（BuildingService.java:340-346）：
`3001 / "状态冲突: 工作人口由生产建筑满编自动占用，产率随全城人口自动调节，无需手动调整"`
（game.ts 仍声明此接口，Rust 可保留同样行为以保证兼容。）

### 4.5 `POST /api/cities/{id}/storage-ratio`

Body：`{ food?: number; stone?: number; oil?: number; rare?: number }`（缺省各 25，int）

```ts
data: {
  message: string;          // "存储配比已更新"
  storeFoodPct: number; storeStonePct: number; storeOilPct: number; storeRarePct: number;
}
```
错误：`1001 参数错误: 四项存储比例必须为 0~100，且总和为 100`（任一 <0 或和≠100）。

### 4.6 `POST /api/cities/{id}/townhall/upgrade`

Body: 无。`data: { finishAt: number }`
错误：
| code | message |
| --- | --- |
| 3002 | `卡槽/槽位已占用: 市政中心升级进行中` |
| 3002 | `卡槽/槽位已占用: 建筑卡槽已满（…）` |
| 3001 | `状态冲突: 城市已达 10 级上限` |
| 3001 | `状态冲突: <townhallBlockReason>` |
| 3001 | `状态冲突: 请先选择种族，再将市政中心升到 4 级`（target==4 且未选种族） |
| 2001 | `资源不足` |

`townhallBlockReason`（target = level+1）文本：
- target≥6：`需要城墙 ≥ {target-1} 级`；或 `需要 {target} 座 ≥{target} 级建筑（当前 {count} 座）`
- target<6：`需要城墙 ≥ {target/2} 级`；`需要生产建筑 ≥ {target} 座（每座 ≥ {target-1} 级）`；`需要住宅 ≥ {target} 座（每座 ≥ {target} 级）`

---

## 5. 生产（征兵）

### 5.1 `GET /api/cities/{id}/production`

Auth: yes。

```ts
data: {
  factoryLevel: number;    // max level building_type=11
  factories: Array<{
    id: number; level: number;
    cap: number;           // level+1
    used: number;
    orders: Array<{ id:number; name:string; unitType:number; count:number; finishAt:number }>;
  }>;
  troops: Array<{
    id:number; name:string; alias:number|string; lore:number|string; desc:string;
    category:string; hp:number; armor:number; atk:number; speed:number; range:number;
    load:number; foodPerUnit:number; buildSec:number;
    vsAir:number; vsGround:number; vsSea:number; vsFort:number;
    cost:{ stone:number; oil:number; rare:number; pop:number };
    unlocked:boolean; reason:string|null; factoryReq:number;
  }>;
  units: Array<{ unittype: number; unitcount: number }>;   // 注意全小写键
  idlePop: number;
  hqLevel: number;         // 指挥部(building_type=16)
  unitCap: number;         // 指挥部等级 → 每支行军上限
  resources: { food:number; stone:number; oil:number; rare:number; gold:number };
}
```
错误：`1001 参数错误: 兵工厂尚未建造（城市内政 → 建造）`；`4002 无权限`。
副作用：先惰性完工、再对排队订单按当前科技重算（`reflowQueuedTrainingForCity`）。
注：`alias`/`lore` 在小程序端为种族文案，后端按 raceKey 取；`troops` 跳过 `retired`。

### 5.2 `POST /api/cities/{id}/production`

Body：`{ unitType: number; count: number; factoryId?: number|null }`
data：`null`

错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 该兵种已退役，无法招募` |
| 1001 | `参数错误: 兵种未解锁：<reason>` |
| 1001 | `参数错误: 兵工厂尚未建造` |
| 1001 | `参数错误: 指定兵工厂不存在` |
| 1001 | `参数错误: 该兵工厂等级不足，生产 <name> 需要兵工厂 N 级` |
| 3002 | `卡槽/槽位已占用: 产能已满，不能招兵（队列容量 = 兵工厂等级 + 1）` |
| 2001 | `资源不足（需 矿X / 油Y / 稀Z）` |
| 2002 | `人口不足: 空闲人口不足（当前 X，需 Y），请等待人口恢复` |

NPE 风险：body 缺 `unitType`/`count` → `((Number)null).intValue()` → HTTP 500 / 5001。

### 5.3 `POST /api/cities/{id}/production/rapid`

Body：`{ unitType: number; count: number }`（count = **每槽**数量）

```ts
data: { orders: number; totalCount: number; perSlot: number }
```
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 每槽数量必须大于 0` |
| 1001 | `参数错误: 该兵种已退役，无法招募` |
| 1001 | `参数错误: 兵种未解锁：<reason>` |
| 1001 | `参数错误: 兵工厂尚未建造` |
| 3002 | `卡槽/槽位已占用: 所有兵工厂队列已满，无法快速暴兵（新订单直接拒绝）` |
| 2001 | `资源不足（需 矿X / 油Y / 稀Z）` |
| 2002 | 同上人口 |

### 5.4 `POST /api/cities/{id}/production/reallocate`

Body: 无（Controller 不读 body）。

```ts
data: { moved: number; factories: number; message: string }  // message = "已重新调配 N 个订单，达标兵工厂已并行生产"
```
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 当前没有进行中的训练订单` |
| 1001 | `参数错误: 兵工厂尚未建造` |
| 1001 | `参数错误: 订单兵种不存在，无法重新调配` |
| 3002 | `卡槽/槽位已占用: 达标兵工厂的队列卡槽不足，无法重新调配全部订单` |

### 5.5 `POST /api/cities/{id}/production/disband`

Body：`{ unitType: number; count: number }`（count 为 long）

```ts
data: { unitType: number; count: number; popReturned: number }
```
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 解散数量必须大于 0` |
| 1001 | `参数错误: 存量不足，无法解散 {count} 个 {def.name}` |
| 1001 | `参数错误: 该兵种已退役，无法招募`（复用校验路径） |

### 5.6 `POST /api/production/orders/{orderId}/cancel`

Body: 无。data: `null`
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 订单不存在` |
| 3001 | `状态冲突: 订单已完成，无法取消` |
| 4002 | `无权限` |

取消按已耗时比例返还资源（ProductionService.cancel）。

---

## 6. 地图

### 6.1 `GET /api/map/cities`

Auth: yes。Query: 无。**不分页、全服返回**，`ORDER BY power DESC`。

```ts
data: Array<{
  cityId: number; cityName: string;
  playerId: number; playerName: string;
  tileId: number; x: number; y: number;
  townhallLevel: number;
  power: number;      // COALESCE(player_power_snapshot.power, 0)
}>
```

### 6.2 `GET /api/map/tiles`

Auth: yes（仅需登录，不校验归属）。
Query（全部可选，缺省即默认值）：

| 参数 | 类型 | 默认 | 处理 |
| --- | --- | --- | --- |
| minX | int | 0 | `max(0, v)` |
| minY | int | 0 | `max(0, v)` |
| maxX | int | 99 | `min(99, v)` |
| maxY | int | 99 | `min(99, v)` |

窗口为闭区间 `x BETWEEN minX AND maxX AND y BETWEEN minY AND maxY`；**无 limit/分页**（最大 100×100=1 万行），`ORDER BY y,x`。

```ts
data: Array<Tile>
interface Tile {
  id: number; x: number; y: number;
  terrain: 1|2|3|4|5|6|7|8;  // 1平原 2山地 3海洋 4草原 5森林 6沼泽 7海底森林 8海底油田
  level: number;
  status: 1|2|3|4;           // 1无主 2玩家城市 3已占领野地 4寇
  ownerCityId: number|null;
  cityName: string|null;
  playerId: number|null;
  playerName: string|null;
  townhallLevel: number|null;
  power: number|null;
  nextDecayAt: string|null;  // ISO-8601（OffsetDateTime 直出），仅 status=3 有值
  bonus?: { food:number; stone:number; oil:number; rare:number } | null; // 仅 status 1/3，值为 round(mult*100)
  jewelCandidates?: number[] | null;   // 仅 status 1/3
  defenderTech?: number | null;        // 仅 status 1
  defenderMaxTypes?: number | null;    // 仅 status 1
  defenderMinCount?: number | null;    // 仅 status 1
  defenderMaxCount?: number | null;    // 仅 status 1
}
```
注：status=2/4 时 `bonus`、`jewelCandidates`、`defender*` 为 `null`（未赋值）。

---

## 7. `/api/wildlands`（我的野地）

### 7.1 `GET /api/wildlands`

Auth: yes。附带结算：每城 `settleAndLoad` + `settleCollects`。

```ts
data: {
  total: number;
  cities: Array<{ id:number; name:string; townhallLevel:number; count:number; cap:number }>; // cap = min(11, townhallLevel+1)
  wildlands: Array<{
    tileId:number; x:number; y:number;
    terrain:number; terrainName:string;
    level:number;
    nextDecayAt: string|null;   // ISO-8601 字符串
    cityId:number; cityName:string;
    bonus:{ food:number; stone:number; oil:number; rare:number };
    garrison: Array<{
      expeditionId:number;
      units: Record<string, number>;          // {"3": 120, ...}
      resources:{ food:number; stone:number; oil:number; rare:number; gold:number };
      officer:{ id:number; name:string; logi:number } | null;
      collecting: boolean;
      collect?: {
        startAt:number; elapsedSec:number; credited:number;
        W:number; L:number; N:number; R:number; Lg:number;
        keys: string[]|null;
        projectedTotal:number; projectedPer:number;
        officerId:number|null; officerName:string|null;
        capped:boolean;
      } | null;
    }>;
    hasGarrison: boolean;
    collecting: boolean;
    jewelCandidates: number[];
  }>;
}
```
无业务错误（除 4001）。

### 7.2 `POST /api/wildlands/{tileId}/abandon`

Body: 无。
```ts
data: { tileId: number; released: true }
```
错误：
| code | message |
| --- | --- |
| 3004 | `目标地块状态不满足: 该地块不是你的已占领野地` |
| 4002 | `无权限` |
| 3001 | `状态冲突: 该野地仍有驻军，请先在「我的野地」召回驻军后再放弃` |

### 7.3 `POST /api/wildlands/{tileId}/found-city`

Body（可缺省）：`{ name?: string; troopAbbr?: string }`
缺省命名：`"新城" + x + "." + y`，简称 `"新"`。

```ts
data: {
  cityId:number; name:string; tileId:number;
  food:number; stone:number; oil:number; rare:number; gold:number;  // 扣除各 5000 后的剩余
  population:number;   // 100
  troops: any;         // 迁移到新城的部队快照（survivors(target)），结构 UNKNOWN
}
```
错误：
| code | message |
| --- | --- |
| 3004 | `目标地块状态不满足: 该地块不是你的已占领野地` |
| 4002 | `无权限` |
| 1001 | `参数错误: 只有平原可以建城，其他地形只能采集` |
| 3001 | `状态冲突: <城市名额/其他建城限制>`（WildlandService.java:517 多行，含官职城市名额校验） |
| 2001 | `资源不足: 建城需要驻军携带粮食、矿产、石油、稀土、黄金各 5,000；请先派遣卡车并携带资源` |
| 5001 | `系统错误: 新城创建失败` |

### 7.4 `POST /api/wildlands/{tileId}/collect/start`

Body（可缺省）：`{ expeditionId?: number|string; officerId?: number|string }`（`Long.parseLong(v.toString())`，解析失败按 null）

```ts
data: {
  tileId: number; expeditionId: number; collecting: true;
  collect: {  // 同 §7.1 garrison[].collect
    startAt:number; elapsedSec:0; credited:0;
    W:number; L:number; N:number; R:number; Lg:number;
    keys:string[]; projectedTotal:number; projectedPer:number;
    officerId:number|null; officerName:string|null; capped:boolean;
  }
}
```
错误：
| code | message |
| --- | --- |
| 3001 | `状态冲突: 该野地已经在采集中，请先停止当前采集` |
| 3001 | `状态冲突: 该野地没有可采集的驻军，请先派遣部队` |
| 1001 | `参数错误: 指定的驻军不在该野地` |
| 1001 | `参数错误: 该驻军有驻扎军官，请勾选该军官后再开始采集` |
| 1001 | `参数错误: 该驻军没有驻扎军官，不能从参谋部远程指定采集军官` |
| 1001 | `参数错误: 采集军官必须是该驻军的驻扎军官` |
| 1001 | `参数错误: 采集军官不存在` |
| 3001 | `状态冲突: 该地形没有可采集的资源` |
| 3001 | `状态冲突: 驻军没有可计算采集产量的负重` |

### 7.5 `POST /api/wildlands/{tileId}/collect/stop`

Body（可缺省）：`{ expeditionId?: number|string }`

```ts
data: {
  tileId:number; expeditionId:number; collecting:false;
  resources:{ food:number; stone:number; oil:number; rare:number; gold:number };
  jewels: Array<{ jewelType:number; count:number }>;   // 结构见 game.ts JewelRollDetail
  jewelElapsedHours:number; jewelRollCount:number; jewelHitCount:number;
  jewelRolls: Array<{ index:number; hours:number; hit:boolean; jewel: object|null }>;
  jewelGuaranteed:boolean;
  jewelGuaranteedJewel: object|null;
}
```
错误：
| code | message |
| --- | --- |
| 3001 | `状态冲突: 该野地当前没有采集任务` |
| 1001 | `参数错误: 指定的驻军不在该野地` |

---

## 8. `/api/expeditions`

### 8.1 `POST /api/expeditions/preview`

Body：`{ cityId: number; toTileId: number; units: Record<string, number> }`（key 为 troopType 字符串）

```ts
data: {
  distance: number;      // 1 位小数
  speed: number;         // 2 位小数
  marchSec: number;
  residentHalf: boolean; // 目标为己方城市/己方野地 → 行军时间 x0.5
  oilCost: number;
  load: number;          // 总载重
  carry: number;         // load - oilCost
  cityOil: number;
  raceName: string;      // 未选种族 ""
  raceOilMult: number;
  raceUnitCapMult: number;
}
```
错误：`1001 参数错误: 目标地块不存在`；`1001 参数错误: 编队为空`；`4002 无权限`。

### 8.2 `POST /api/expeditions`

Body：
```ts
{
  type: 1|2|3|4|5|6|7|8;   // 1侦查 2掠夺 3征服 4派遣 5运输 6采集 7调动 8城际补给
  cityId: number;
  toTileId: number;
  units: Record<string, number>;          // 必填；key 为 troopType（Integer.parseInt）
  cargo?: Record<string, number>;         // {food,stone,oil,rare,gold}
  officerId?: number;
  formationId?: number;                   // 0..8，越界被 clamp 到 [0,8]
  idempotentKey: string;
}
```
（game.ts 的 `expeditionApi.create` 未发送 `formationId`，但后端支持。）

```ts
data: { expeditionId: number; oilCost: number; arriveAt: number; duplicate?: true }
```
`duplicate:true` 出现在同 `idempotentKey` 重放时（不新建、不扣资源）。

错误（按触发顺序，ExpeditionService.java）：
| code | message |
| --- | --- |
| 4002 | `无权限`（city 不属于玩家） |
| 1001 | `参数错误: 缺少幂等键` |
| 1001 | `参数错误: 不能把部队调往出发城市本身`（type=7 且目标=本城 tile） |
| 1001 | `参数错误: 不能把资源运往出发城市本身`（type=8） |
| 1001 | `参数错误: 目的地不是你的城市，无法调动部队` / `…无法运输资源` |
| 1001 | `参数错误: 只能对己方已占领的野地执行派遣/运输/采集` |
| 1001 | `参数错误: 目的地还没有驻军：请先派一支「派遣」部队过去，再运输/采集` |
| 1001 | `参数错误: 请选择要运输的资源`（运输/城际补给 cargo 为空） |
| 1001 | `参数错误: 军官不空闲（不在参谋部或已任市长），无法带队` |
| 3001 | `状态冲突: 军官正在其它任务中，不能重复带队` |
| 1001 | `参数错误: 编队为空` |
| 1001 | `参数错误: 兵量不足：<troopName> 需要 N，请先征兵` |
| 1001 | `参数错误: 指挥部尚未建造，无法出征` |
| 3002 | `卡槽/槽位已占用: 出征卡槽已满（指挥部 N 级 → S 支，仅移动期间占用）` |
| 1001 | `参数错误: 超过每支兵数上限（指挥部 N 级 → C 个/支）` |
| 2003 | `装载量不足（负重-石油<0）`（无 detail，carry<0 且非 7/8 类） |
| 2003 | `装载量不足（负重-石油<0）: 派遣携带资源超过部队可用载重（可用 C，携带 W）` |
| 2001 | `资源不足（本次需 油N / 粮N / 矿N / 稀N / 金N）` |
| 5001 | `系统错误: <e.getMessage()>` |
| 3003 | `重复操作（幂等冲突）`（仅在 DB 唯一冲突兜底时出现） |

指挥部数值：`HQ_SLOTS = {1:1,2:1,3:2,4:2,5:3,6:4,7:5,8:6,9:7,10:8}`、`HQ_UNIT_CAP = {1:2500,2:4500,3:7500,4:12000,5:18000,6:25000,7:35000,8:55000,9:80000,10:120000}`（ExpeditionService 常量）。

### 8.3 `POST /api/expeditions/{id}/retreat`

Body: 无。data: `null`。撤回后状态 `RETURNING`，返还整趟油耗。
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 出征不存在` |
| 4002 | `无权限` |
| 3001 | `状态冲突: 当前状态不可撤回（重复撤回/已战斗/已返程）` |
| 5001 | `系统错误: 召回时找不到出征记录` |

### 8.4 `GET /api/expeditions/active?cityId=`

Auth: yes。Query：`cityId`（必填，缺失 → 400/参数错误由 Spring 抛 `MissingServletRequestParameterException` → 走 500 handler，实测为 500/5001）。
副作用：先 `expeditionSettleService.settleDue(20)` 补结算（异常仅记日志）。

```ts
data: {
  hqLevel: number;
  slots: number;
  occupied: number;    // MOVING/FIGHTING/RETURNING/RETREATING 计数（含 phantom）
  expeditions: Array<{
    id:number; type:number;
    status:"MOVING"|"ARRIVED"|"FIGHTING"|"RETURNING"|"RETREATING"|"FINISHED";
    fromX:number; fromY:number; fromCityName:string;
    toX:number; toY:number; toTerrainName:string; toStatus:number; toLabel:string;
    toCityName?: string;
    units: Record<string, number>;
    departAt:number; endAt:number;   // endAt=0 当无
    canRetreat:boolean;
    phantom?: boolean;               // 域外黑洞返程行（type=9，id=-battleId，指挥部展示用）
  }>;
}
```
`canRetreat = canRetreat(status)`（MOVING/ARRIVED 为 true）。
错误：`4002 无权限`。

---

## 9. `/api/reports`

### 9.1 `GET /api/reports?cityId=&limit=`

Auth: yes。Query：`cityId`（必填 long）、`limit`（默认 50；服务端 `min(limit,100)`，无下限保护）。
**没有 type 过滤参数**（请求中若要按 type 过滤只能前端做）。

```ts
data: Array<{
  id: number;
  type: number;          // 1 城战/2 野地/…（由战斗写入方决定）
  seed: number;          // long
  createdAt: number;     // ms，null→0
  payload: object;       // 解析后的 JSON 对象（解析失败给 {}），已过隐私脱敏
}>
```
`payload` 关键字段（由 ReportPrivacyService 补齐/脱敏）：
- `target: { tileId, tileX, tileY, terrain, terrainName, targetKind:"city"|"kou"|"ownedWildland"|"wildland", targetKindLabel, cityId?, cityName?, cityCode?("#id"), playerId?, townhallLevel?, playerName? }`
- `pvp: boolean`、`pvpLabel: "PVP"|null`（`targetCity != null && tile.status==2 && reportType!=1`）
- pvp 时：`viewerSide:"ATTACKER"|"DEFENDER"`、`privacyHidden:true`，且对手侧 panel 加 `hidden:true, hiddenLabel:"PVP 对手信息已隐藏"` 并删除 `techs/officerStats/officerSkills/formationBonus/formationCounter` 与 unit 的 `atk/armor/hp/speed/range/*Parts/atkFormula/breakdown`。
- 其余（`units`、`panels`、`rounds`、`live` 等）由战斗写入方决定，**结构 UNKNOWN**。

错误：`4002 无权限`（cityId 不存在或不属于当前玩家）。

### 9.2 `GET /api/reports/{id}/live`

Auth: yes。

```ts
data: {
  status: "BATTLE"|"QUEUED"|"FINISHED";
  phase:  "PREP"|"ROUND"|"QUEUED"|"FINISHED";
  prepSeconds: number;   // 10
  roundSeconds: number;  // 30
  readyAt: number;       // ms
  nextRoundAt: number;   // ms
  queuePosition: number;
  round: number;
  maxRounds: number;
  winner: string|null;
  state?: object;        // 运行中；含 panels[]、units[]（PVP 已脱敏），其余键 UNKNOWN
  privacyHidden?: true;
  pvp?: true;
  viewerSide?: "ATTACKER"|"DEFENDER";
}
```
已结束且无 live 快照时：若 payload 内有 `live` 则回放该对象；否则返回 `{status:"FINISHED",phase:"FINISHED"}`。
错误：`1001 参数错误: 战报不存在`；`4002 无权限`。

### 9.3 `POST /api/reports/{id}/command`

Body：
```ts
{ commands: Array<{
    troopType?: number;    // 缺失/非数字 → 该条被丢弃
    action?: "ADVANCE"|"HOLD"|"BACK"|"TARGET"|string;  // 默认 "ADVANCE"；后端不校验取值，原样下发引擎
    targetType?: number|null;
}> }
```
```ts
data: { ok: true; queued: number; phase: string; nextRoundAt: number }
   | { ok: false; reason: "战斗已结束或不存在" | "不是你的战斗" }
```
语义（BattleEngine.Command / act，BattleEngine.java:77-79、918-984）：
- 指令 key 为 `sideName:troopType`（`"进攻方:<type>"` / `"防守方:<type>"`），同一回合按单位取用。
- `HOLD`：不移动（仍会攻击射程内目标）。
- `BACK`：进攻方 `pos+speed`、防守方 `pos-speed`（clamp 0..L）。
- 其它任意值（含 `ADVANCE`、`TARGET`）走"推进"分支；`targetType` 对**任何** action 都作为优先目标（只接受该兵种）。
- 首回合进攻方不攻击。指令在下一回合生效；`queued` = 待生效条数。
错误：仅 `1001 战报不存在` / `4002`（其余以 `{ok:false,...}` 成功返回）。

---

## 10. 科技

### 10.1 `GET /api/cities/{id}/tech`

Auth: yes。

```ts
data: {
  labLevel: number;   // 科研中心(building_type=19) 最高等级，0 表示未建
  slots: number;      // 固定 2
  projects: Array<{ id:number; techId:number; name:string; targetLevel:number; finishAt:number }>;
  techs: Array<{
    id:number; name:string; category:string; effect:string;
    level:number; capLevel:number;
    effectiveLevel:number;
    effectiveReason:string|null;
    queued:boolean; canResearch:boolean; reason:string|null;
    nextCost: { food:number; stone:number; oil:number; rare:number; gold:number; timeSec:number } | null;
  }>;
  gold:number;
  raceTechCostMult:number; raceTechSpeedMult:number; raceName:string; // 未选种族 ""
}
```
排序：可研究者优先 → level → id。

### 10.2 `POST /api/cities/{id}/tech/{techId}/start`

Body: 无。data: `null`。
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 科研中心尚未建造` |
| 3002 | `卡槽/槽位已占用: 本城研究槽已满（每城固定 2 个，10.1）` |
| 3002 | `卡槽/槽位已占用: 同一科技不能重复排队（10.4）` |
| 3001 | `状态冲突: <capReason>` |
| 3001 | `状态冲突: <prereqReason>` |
| 2001 | `资源不足（需 金N / 矿N / 油N / 稀N / 粮N）` |

`capReason` 可能文本：
- `需「科研中心」≥ N 级（快速动员/科研协作要求科研中心等级 ≥ 目标级+1，10.1）`
- `需「科研中心」≥ N 级（研究等级不能超过本城科研中心等级）`
- `需「<building>」≥ N 级（生产科技研究等级不能超过对应生产建筑等级）`
- `需「<building>」≥ N 级（侦查/反侦查可研究上限受机场限制）`
- `需「医院」≥ N 级（伤病治愈科技等级不能超过医院等级）`
- `研究等级受本城建筑等级限制（10.1）`（兜底）

`prereqReason`：`研究 N 级需「<building>」≥ N 级` / `需前置建筑「<building>」≥ N 级`

### 10.3 `POST /api/tech/projects/{projectId}/cancel`

Body: 无。data: `null`。返还 `floor(cost*0.8)`。
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 研究项目不存在` |
| 3001 | `状态冲突: 研究已完成，无法取消` |
| 1001 | `参数错误: 研究项目所属城市不存在` |

---

## 11. 排行榜

分页归一化：`page = max(1,page)`；`size = clamp(size,1,100)`；`page`/`size` 默认 1/30（Controller 默认值）。`total` 均为全服玩家数。

### 11.1 `GET /api/leaderboard/power?page=&size=`

```ts
data: {
  page:number; size:number; total:number;
  list: Array<{
    rank:number; playerId:number; username:string;
    raceId:number;        // 未选种族为 0
    raceName:string;      // 未选种族 "未选择"
    raceKey:string|null;
    cityCount:number;
    power:number; army:number; tech:number; defense:number; officer:number; formation:number;
    me:boolean;
  }>;
  me: { rank:number|null; power:number|null; live:{ power:number; army:number; tech:number; defense:number; officer:number; formation:number } };
}
```
错误：`4001 未登录`（player 行不存在）。

### 11.2 `GET /api/leaderboard/official?page=&size=`

```ts
data: {
  page:number; size:number; total:number;
  list: Array<{
    rank:number; playerId:number; username:string;
    raceId:number; raceName:string; raceKey:string|null;
    cityCount:number;
    rankCode:number;   // 1..18
    rankName:string;   // 从九品..正一品
    power:number;
    me:boolean;
  }>;
  me: { rank:number|null; power:number|null; live:null };
}
```
排序：品级降序，同品级按战力降序。

### 11.3 `GET /api/leaderboard/me`

```ts
data: { live: { power,army,tech,defense,officer,formation }; rank:number|null; power:number|null }
```

---

## 12. 公告

### 12.1 `GET /api/announcements`

Auth: yes。

```ts
data: {
  items: Array<{
    id:number; announcementId:number;
    title:string; body:string;
    attachments: Array<
      | { type:"resource"; count:number; key:"food"|"stone"|"oil"|"rare"|"gold"; name:string; iconKind:"resources"; iconId:number }
      | { type:"item"; count:number; itemType:number; name:string; iconKind:"items"; iconId:number }
      | { type:"jewel"; count:number; jewelType:number; name:string; iconKind:"jewels"; iconId:number }
    >;
    publishAt:number; expireAt:number;
    read:boolean; claimed:boolean; expired:boolean; claimable:boolean;
    claimedAt:number|null;
  }>;
  unread: number;
}
```
`claimable = !read?` 否 —— 实际：`!claimed && !expired && attachments 非空`（见 §12.4 校验）。

### 12.2 `GET /api/announcements/unread`

```ts
data: { unread: number }
```

### 12.3 `POST /api/announcements/{id}/read`

Body: 无。`data: { ok: true }`。不存在则静默成功（不报错）。

### 12.4 `POST /api/announcements/{id}/claim`

Body: 无。

```ts
data: {
  id:number; cityId:number;
  rewards: Array<attachment>;   // 同 §12.1，作为回执
  food:number; stone:number; oil:number; rare:number; gold:number;  // 各类合计
  claimedAt:number;
}
```
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 公告不存在` |
| 3001 | `状态冲突: 该公告奖励已领取` |
| 3001 | `状态冲突: 该公告奖励已过期` |
| 1001 | `参数错误: 该公告没有可领取奖励` |
| 3001 | `状态冲突: 请先建立城市后再领取` |
| 1001 | `参数错误: 未知资源类型: <key>` |
| 1001 | `参数错误: 未知附件类型: <type>` |

---

## 13. 道具

### 13.1 `GET /api/items`

```ts
data: Array<{ type:number; category:string; name:string; icon:string; desc:string; count:number }>
```
按 `item` 表玩家持有行输出；配置缺失会抛 `IllegalArgumentException("未知道具: id")` → 500/5001。

### 13.2 `GET /api/items/queues?cityId=`

```ts
data: Array<{
  targetType: "building"|"townhall"|"production"|"tech"|"defense"|"expedition";
  targetId: number;
  label: string;      // 例："建筑 · 农场 升级至 Lv5" / "征兵 · 民兵 ×10" / "出征 · 派遣 去程"
  finishAt: number;   // ms
  remainingSec: number;
}>
```
按 `finishAt` 升序。错误：`4002 无权限: 城市不属于当前玩家`。

### 13.3 `POST /api/items/use`

Body：`{ cityId:number; itemType:number; ...其余按道具类型 }`

```ts
data: {
  itemName: string;
  remaining: number;
  // 按分支附加：
  message?: string;
  population?: number; idlePop?: number;          // 23 人口令
  x?: number; y?: number; tileId?: number;        // 24/25 迁城
  until?: number; total?: number;                 // 26 施工队扩编（until=ms, total=10）
  buildings?: number; townhall?: boolean; townhallLevel?: number;  // 33 完工令
  finishAt?: number; reducedSec?: number;         // 27..32 加速
}
```

道具 id 与语义（ItemService 常量）：
| type | 语义 | 额外 body |
| --- | --- | --- |
| 8/9/10 | 四资源各 +30000/+80000/+200000 | 无 |
| 11/12/13 | 黄金 +30000/+80000/+200000 | 无 |
| 14 | 指定资源 +50000 | `resourceType:"food"|"stone"|"oil"|"rare"` |
| 15/16/17 | 随机珠宝 1/3/5 颗 | 无 |
| 18/19/20 | 指定珠宝 1/3/5 颗 | `jewelType:1..5` |
| 23 | 人口补满至 max(popCap, workingPop) | 无 |
| 24 | 随机迁城（离海≥5 格的无主平原） | 无 |
| 25 | 指定坐标迁城 | `x,y` |
| 26 | 施工队上限 10，72h | 无 |
| 27/28/29/30/31/32 | 加速 -30%/10min/立即/1h/3h/5h | `targetType,targetId` |
| 33 | 全部在建完工 | 无 |
| 34 | 换族 | `raceId` |

错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 道具数量不足` / `参数错误: 道具不存在` |
| 4002 | `无权限: 城市不属于当前玩家` |
| 1001 | `参数错误: 请输入迁城坐标` / `参数错误: 请选择要更换的种族` / `参数错误: 该道具请在军官/阵法界面使用` |
| 1001 | `参数错误: 请选择粮/矿/油/稀之一` / `参数错误: 请选择珠宝类别（1~5）` / `参数错误: 未知宝箱` |
| 1001 | `参数错误: 请选择要加速的队列` / `建筑升级队列不存在` / `市政中心升级队列不存在` / `征兵队列不存在` / `科技队列不存在` / `城防队列不存在` / `出征队列不存在` / `该出征当前不在行军队列` / `未知队列类型` / `该队列没有可加速的完成时间` |
| 3001 | `状态冲突: 队列已结束或无法加速` / `当前没有正在施工的建筑或市政中心升级` / `请先放弃当前城市的全部野地，再使用迁城道具` |
| 3001 | `状态冲突: 找不到符合离海 5 格条件的无主平原` / `找不到可迁入的无主平原` |

注：`cityId`/`itemType` 非数字时 Controller 静默取 0（不报错），随后因"道具数量不足"或"城市不属于"失败。

---

## 14. 医院

### 14.1 `GET /api/cities/{cityId}/hospital`

Auth: yes。

```ts
data: {
  cityId:number;
  hospitalLevel:number;
  techLevel:number;      // 伤病治愈科技(23) 等级
  ratePct:number;        // round(min(1, 0.10 + 0.05*techLevel) * 100)
  windowHours:number;    // 24
  losses: Array<{ troopType:number; name:string; count:number; goldPerUnit:number; gold:number; lastLostAt:number }>;
  totalGold:number;
  gold:number;
  canHeal:boolean;
  reason:string|null;    // "近24小时没有可治疗部队" | "黄金不足，还需要 N" | null
}
```
错误：`4002 无权限`；`1001 参数错误: 医院尚未建造`。

### 14.2 `POST /api/cities/{cityId}/hospital/heal`

Body: 无。

```ts
data: { healed: Record<string, number>; gold: number; goldLeft: number }  // healed 键为 troopType 字符串
```
错误：
| code | message |
| --- | --- |
| 4002 | `无权限` |
| 1001 | `参数错误: 医院尚未建造` |
| 3001 | `状态冲突: 近24小时没有可治疗部队` |
| 2001 | `资源不足: 黄金不足（需 N，当前 M）` |

`goldPerUnit = max(1, round((stone*60 + oil*100 + rare*160)/1000 * 0.30))`。

---

## 15. 种族 / 官职 / 签到

### 15.1 `GET /api/race`

```ts
data: {
  races: Array<{ id:number; key:string; name:string; color:string; desc:string;
                 counters:number; counterName:string; branch:number; branchName:string;
                 bonusTexts:string[]; selected:boolean }>;
  selectedId: number|null;
  eligible: boolean;         // 任一城市 townhallLevel>=4 或正在升到 >=4
  needChoice: boolean;       // eligible && selectedId==null
  changeItemId: number;
  unlockTownhallLevel: number; // 4
}
```

### 15.2 `POST /api/race/choose`

Body：`{ raceId: number }`（非数字 → `1001 参数错误: 请选择种族`）
data：同 §15.1（选择后再返回视图）。
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 未知种族` |
| 3001 | `状态冲突: 已选择种族，如需更改请使用换族令` |
| 3001 | `状态冲突: 市政中心达到 4 级后才可选择种族` |
| 3001 | `状态冲突: 种族选择失败，请重试` |

### 15.3 `GET /api/rank`

```ts
data: {
  rankCode:number; rankName:string; citySlots:number; cityCount:number; maxRank:boolean;
  nextRankCode?:number; nextRankName?:string; nextCitySlots?:number; citySlotGain?:number;
  rewardText:string|null;
  cost: Array<{ type:number; name:string; icon:string; need:number; owned:number; enough:boolean }>;
  canPromote:boolean;
  reason:string|null;   // "珠宝不足：…" | "已至正一品（最高官职），无法继续晋升"
  ranks: Array<{ code:number; name:string; citySlots:number }>;
}
```
品级 1..18（从九品→正一品），城市名额 `[1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10]`。

### 15.4 `POST /api/rank/promote`

Body: 无。data：同 §15.3（晋升后视图）。
错误：
| code | message |
| --- | --- |
| 4001 | `未登录` |
| 3001 | `状态冲突: 已至正一品，无法继续晋升` |
| 2001 | `资源不足: 升品珠宝不足：<珠宝> 缺 N 颗、…` |

### 15.5 `GET /api/signin`

```ts
data: {
  today:string;              // "yyyy-MM-dd"，Asia/Shanghai
  signedToday:boolean;
  cycle:number; cycleDays:number; cycleDaysMax:number; totalDays:number;
  lastSignDate:string|null;
  daily: Array<{ itemType:number; label:string; randomized:boolean }>;
  registration: Array<{ itemType:number; label:string; randomized:boolean }>;
  milestones: Array<{ day:number; claimed:boolean; unlocked:boolean;
                      rewards:Array<{ itemType:number; label:string; randomized:boolean }> }>;
  rewards?: Array<{ itemType:number; count:number; label:string; name:string; icon:string }>; // 仅签到成功时
}
```
注：**没有 `rewards` 字段在 GET**（TS 里为可选）。

### 15.6 `POST /api/signin`

Body: 无。data：同 §15.5，并 `signedToday=true` + `rewards`（本次发放明细，含里程碑）。
错误：`3001 状态冲突: 今日已签到，明天再来`。
规则：UTC+8 自然日；28 天一轮，跨轮 `cycle+1`、`cycleDays=1`、里程碑清零；总天数不清零。

---

## 16. `/api/defense`

### 16.1 `GET /api/defense?cityId=`

Auth: yes。

```ts
data: {
  wallLevel:number;
  space:number;    // floor(10000 * wallLevel * (1+0.15*城防空间科技等级))；城墙 0 级为 0
  used:number;     // Σ 在场座数*space（不含排队）
  weapons: Array<{
    id:number; name:string; desc:string; space:number; hp:number; armor:number; atk:number;
    range:number; vsAir:number; vsGround:number; vsSea:number;
    buildSec:number;
    cost:{ stone:number; oil:number; rare:number };
    count:number;      // 存量
  }>;
  orders: Array<{ id:number; weapon:number; name:string; count:number; finishAt:number }>;
  resources: { stone:number; oil:number; rare:number };
}
```
副作用：先惰性完工到点订单。

### 16.2 `POST /api/defense/build`

Body：`{ cityId:number; weapon:number; count:number }`
data: `null`（Void）。
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 尚未建造城墙，无法建设城防武器` |
| 1001 | `参数错误: 建设座数至少 1 座` |
| 3002 | `卡槽/槽位已占用: 城防空间不足：还需 N，剩余 M（基础空间 = 10,000 × 城墙等级，可研究城防空间科技提升）` |
| 2001 | `资源不足: 资源不足：需 矿 N / 油 N / 稀 N` |
| 4002 | `无权限` |

建设时间串行：`finish = max(now, 最后一条订单.finishAt) + buildSec*count`。

### 16.3 `POST /api/defense/orders/{id}/cancel`

Body: 无。data: `null`。全额返还矿/油/稀。
错误：
| code | message |
| --- | --- |
| 1001 | `参数错误: 订单不存在或已完工` |
| 4002 | `无权限` |

---

## 附录 A. 端点清单与鉴权

| # | Method | Path | Auth |
| --- | --- | --- | --- |
| – | GET | `/api/health` | **不存在（§1）** |
| 1 | GET | `/api/auth/captcha` | no |
| 2 | GET | `/api/auth/public-key` | no |
| 3 | POST | `/api/auth/register` | no |
| 4 | POST | `/api/auth/login` | no |
| 5 | POST | `/api/auth/logout` | no |
| 6 | GET | `/api/cities` | yes |
| 7 | GET | `/api/cities/{id}/detail` | yes |
| 8 | POST | `/api/cities/{id}/tax` | yes |
| 9 | POST | `/api/cities/{id}/buildings` | yes |
| 10 | POST | `/api/cities/{id}/buildings/{buildingId}/upgrade` | yes |
| 11 | POST | `/api/cities/{id}/buildings/{buildingId}/downgrade` | yes |
| 12 | POST | `/api/cities/{id}/buildings/{buildingId}/workers` | yes |
| 13 | POST | `/api/cities/{id}/storage-ratio` | yes |
| 14 | POST | `/api/cities/{id}/townhall/upgrade` | yes |
| 15 | GET | `/api/cities/{id}/production` | yes |
| 16 | POST | `/api/cities/{id}/production` | yes |
| 17 | POST | `/api/cities/{id}/production/rapid` | yes |
| 18 | POST | `/api/cities/{id}/production/reallocate` | yes |
| 19 | POST | `/api/cities/{id}/production/disband` | yes |
| 20 | POST | `/api/production/orders/{orderId}/cancel` | yes |
| 21 | GET | `/api/map/cities` | yes |
| 22 | GET | `/api/map/tiles` | yes |
| 23 | GET | `/api/wildlands` | yes |
| 24 | POST | `/api/wildlands/{tileId}/abandon` | yes |
| 25 | POST | `/api/wildlands/{tileId}/found-city` | yes |
| 26 | POST | `/api/wildlands/{tileId}/collect/start` | yes |
| 27 | POST | `/api/wildlands/{tileId}/collect/stop` | yes |
| 28 | POST | `/api/expeditions/preview` | yes |
| 29 | POST | `/api/expeditions` | yes |
| 30 | POST | `/api/expeditions/{id}/retreat` | yes |
| 31 | GET | `/api/expeditions/active` | yes |
| 32 | GET | `/api/reports` | yes |
| 33 | GET | `/api/reports/{id}/live` | yes |
| 34 | POST | `/api/reports/{id}/command` | yes |
| 35 | GET | `/api/cities/{id}/tech` | yes |
| 36 | POST | `/api/cities/{id}/tech/{techId}/start` | yes |
| 37 | POST | `/api/tech/projects/{projectId}/cancel` | yes |
| 38 | GET | `/api/leaderboard/power` | yes |
| 39 | GET | `/api/leaderboard/official` | yes |
| 40 | GET | `/api/leaderboard/me` | yes |
| 41 | GET | `/api/announcements` | yes |
| 42 | GET | `/api/announcements/unread` | yes |
| 43 | POST | `/api/announcements/{id}/read` | yes |
| 44 | POST | `/api/announcements/{id}/claim` | yes |
| 45 | GET | `/api/items` | yes |
| 46 | GET | `/api/items/queues` | yes |
| 47 | POST | `/api/items/use` | yes |
| 48 | GET | `/api/cities/{cityId}/hospital` | yes |
| 49 | POST | `/api/cities/{cityId}/hospital/heal` | yes |
| 50 | GET | `/api/race` | yes |
| 51 | POST | `/api/race/choose` | yes |
| 52 | GET | `/api/rank` | yes |
| 53 | POST | `/api/rank/promote` | yes |
| 54 | GET | `/api/signin` | yes |
| 55 | POST | `/api/signin` | yes |
| 56 | GET | `/api/defense` | yes |
| 57 | POST | `/api/defense/build` | yes |
| 58 | POST | `/api/defense/orders/{id}/cancel` | yes |

合计：**58 个已实现端点**（不含不存在的 `/api/health`）。

## 附录 B. 未在 Java 侧存在的端点（勿凭空实现）

- `/api/reports/{id}`（Rust 骨架里有，Java 无）
- `/api/expeditions` 之外的 `/api/expedition/*` 单数路由（无）
- `/api/cities/{id}/hospital/heal` 之外的医院批量接口（无）
- 任何 `/api/health`、`/api/version`、`/api/metrics`

Rust 骨架 `main.rs` 额外实现了 `/api/reports/{id}`、`/api/leaderboard/power`（空实现）等，属于骨架越界，不属于 Java 契约。

## 附录 C. UNKNOWN 清单（已查位置，但仓库内无权威定义）

| 项 | 已查位置 | 说明 |
| --- | --- | --- |
| `/api/health` 的 `buildTime`、`version` | 全仓 grep `buildTime`/`BUILD_TIME`：0 命中；无 actuator | Java 无该端点；Rust 骨架只有 status/db/engine/configVersion/serverTime |
| `ratesDetail.cityGarrisonUnits/trainingQueue/fieldGarrisonUnits` 元素结构 | `ProductionCalculator.java`（未逐行核对） | Rust 骨架自行定义为 `{unitType,name,count,food}` / `{unitType,name,count,finishAt}` |
| 战报 `payload` 全量结构（`rounds`/`units`/`panels`/`battlefield`） | `BattleEngine.java`（1436 行，仅读关键段） | 由引擎 `writeReport` 生成；仅 privacy 相关键可确认 |
| `live.state` 内部结构 | `LiveBattleService.liveMap` | 已知含 panels/units；其余键未核 |
| `found-city` 的 `troops` 字段结构 | `WildlandService.survivors()` | 为队伍快照，未逐字段列 |
