# -*- coding: utf-8 -*-
"""AG 后端 OpenAPI 3.0.3 —— components.schemas 定义。

字段来源：
  * crates/ag-server/src/*.rs 中各 handler 的 `json!({...})` 输出；
  * frontend/src/api/game.ts 的 TypeScript 类型（前端消费契约）；
  * CONTRACT.md 中叶段说明。

运行 `python tools/gen_openapi.py` 会把这些 dict 写入 assets/openapi.json。
"""

T = "object"


def ref(name):
    return {"$ref": "#/components/schemas/" + name}


def O(props, required=None, desc=None, example=None, nullable=None, addl=None):
    s = {"type": "object", "properties": props}
    if required:
        s["required"] = list(required)
    if desc:
        s["description"] = desc
    if example is not None:
        s["example"] = example
    if nullable:
        s["nullable"] = True
    if addl is not None:
        s["additionalProperties"] = addl
    return s


def A(items, desc=None, example=None):
    s = {"type": "array", "items": items}
    if desc:
        s["description"] = desc
    if example is not None:
        s["example"] = example
    return s


def I(desc=None, example=None, enum=None, fmt=None, minimal=None, maximal=None):
    s = {"type": "integer"}
    if fmt:
        s["format"] = fmt
    if desc:
        s["description"] = desc
    if example is not None:
        s["example"] = example
    if enum is not None:
        s["enum"] = enum
    if minimal is not None:
        s["minimum"] = minimal
    if maximal is not None:
        s["maximum"] = maximal
    return s


L = lambda d=None, e=None, en=None, mi=None, ma=None: I(d, e, en, "int64", mi, ma)


def N(desc=None, example=None):
    s = {"type": "number", "format": "double"}
    if desc:
        s["description"] = desc
    if example is not None:
        s["example"] = example
    return s


def S(desc=None, example=None, enum=None, default=None, fmt=None):
    s = {"type": "string"}
    if fmt:
        s["format"] = fmt
    if desc:
        s["description"] = desc
    if example is not None:
        s["example"] = example
    if enum is not None:
        s["enum"] = enum
    if default is not None:
        s["default"] = default
    return s


def B(desc=None, example=None):
    s = {"type": "boolean"}
    if desc:
        s["description"] = desc
    if example is not None:
        s["example"] = example
    return s


def NULLABLE_OBJ(desc="成功时无额外数据（data=null）"):
    return {"type": "object", "nullable": True, "description": desc}


def TMS(desc="时间戳（epoch 毫秒）", example=1765432100123):
    return I(desc, example, fmt="int64")


# --------------------------------------------------------------------------
# 通用资源
# --------------------------------------------------------------------------
RES_REQ = ["food", "stone", "oil", "rare", "gold"]
RESOURCES = O(
    {
        "food": L("粮食", 128400),
        "stone": L("石头", 64200),
        "oil": L("石油", 31250),
        "rare": L("稀有资源", 8100),
        "gold": L("金币", 1560),
    },
    RES_REQ,
    "资源五元组（阈值/消耗中有时只出现前四项）",
    {"food": 128400, "stone": 64200, "oil": 31250, "rare": 8100, "gold": 1560},
)

RESOURCES4 = O(
    {
        "food": L("粮食", 128400),
        "stone": L("石头", 64200),
        "oil": L("石油", 31250),
        "rare": L("稀有资源", 8100),
    },
    ["food", "stone", "oil", "rare"],
    "四资源（构建/成本使用，不含金币）",
    {"food": 128400, "stone": 64200, "oil": 31250, "rare": 8100},
)

COST4 = O(
    {"food": L(None, 3200), "stone": L(None, 1800), "oil": L(None, 900), "rare": L(None, 120)},
    ["food", "stone", "oil", "rare"],
    "建造/升级成本（四资源）",
    {"food": 3200, "stone": 1800, "oil": 900, "rare": 120},
)

CAPS = O(
    {
        "food": L("粮食上限", 260000),
        "stone": L("石头上限", 130000),
        "oil": L("石油上限", 65000),
        "rare": L("稀有上限", 20000),
        "gold": L("金币上限", 5000),
    },
    RES_REQ,
    "资源上限",
    {"food": 260000, "stone": 130000, "oil": 65000, "rare": 20000, "gold": 5000},
)

RATE_BASE = O(
    {"food": L("基础产量", 4800), "stone": L(None, 1100), "oil": L(None, 600), "rare": L(None, 80)},
    ["food", "stone", "oil", "rare"],
    "基础产量（未乘各种系数）",
)

MULT4 = O(
    {"food": N("系数", 1.15), "stone": N(None, 1.0), "oil": N(None, 1.0), "rare": N(None, 1.0)},
    ["food", "stone", "oil", "rare"],
    "产量系数",
    {"food": 1.15, "stone": 1.0, "oil": 1.0, "rare": 1.0},
)

WILD_PCT = O(
    {"food": I("野地加成（百分比整数）", 120), "stone": I(None, 100), "oil": I(None, 100), "rare": I(None, 100)},
    ["food", "stone", "oil", "rare"],
    "野地加成百分比",
)

# --------------------------------------------------------------------------
# 信封
# --------------------------------------------------------------------------
API_ENVELOPE = O(
    {
        "code": I("业务码，0 表示成功，非 0 见错误码表", 0),
        "message": S("提示信息，成功为 \"ok\"", "ok"),
        "data": {"nullable": True, "description": "业务数据；错误时为 null"},
        "serverTime": TMS("服务器时间"),
        "configVersion": S("配置版本", "0.1.6"),
    },
    ["code", "message", "data", "serverTime", "configVersion"],
    "统一响应信封：所有 /api/** 接口（除 GET /api/health）均返回该结构；业务错误同样是 HTTP 200",
    {"code": 0, "message": "ok", "data": None, "serverTime": 1765432100123, "configVersion": "0.1.6"},
)

ERROR_ENVELOPE = O(
    {
        "code": I(
            "错误码：1001 参数错误 / 1002 数量不符合规则 / 1004 接口不存在 / 2001 资源不足 / "
            "2002 人口不足 / 2003 装载量不足 / 2004 产能已满 / 3001 状态冲突 / 3002 卡槽槽位已占用 / "
            "3003 重复操作 / 3004 地块状态不满足 / 4001 未登录 / 4002 无权限 / 4003 操作频繁 / "
            "5001 系统错误 / 5002 结算失败",
            1001,
        ),
        "message": S("错误信息，通常形如 \"参数错误: cityId\"", "参数错误: cityId"),
        "data": {"nullable": True, "description": "错误时恒为 null"},
        "serverTime": TMS(),
        "configVersion": S(None, "0.1.6"),
    },
    ["code", "message", "data", "serverTime", "configVersion"],
    "错误信封。业务错误返回 HTTP 200 + 非 0 code；仅未匹配的路由返回 HTTP 404 + code 1004",
    {"code": 1001, "message": "参数错误: cityId", "data": None, "serverTime": 1765432100123, "configVersion": "0.1.6"},
)

# --------------------------------------------------------------------------
# 鉴权
# --------------------------------------------------------------------------
CAPTCHA_CHALLENGE = O(
    {
        "id": S("滑块挑战 id，登录/注册时回传", "c1f0a4e2b7d94f0c8a3e5d6b7c8d9e0f"),
        "bg": S("背景图（data URI 或相对路径）", "/captcha/bg/1712.png"),
        "piece": S("可拖动滑块图", "/captcha/piece/1712.png"),
        "expiresIn": I("有效期（秒）", 120),
    },
    ["id", "bg", "piece", "expiresIn"],
    "滑块验证码挑战（一次性，TTL 120 秒；offset 容差 ±4.5）",
    {"id": "c1f0a4e2b7d94f0c8a3e5d6b7c8d9e0f", "bg": "/captcha/bg/1712.png", "piece": "/captcha/piece/1712.png", "expiresIn": 120},
)

PUBLIC_KEY = O(
    {
        "algorithm": S("加密算法", "RSA-OAEP-256"),
        "publicKey": S("PEM 或 base64 公钥，前端用它对密码做 RSA-OAEP 加密，结果作为 passwordCipher"),
        "modulus": S("模数（部分客户端需要）"),
        "exponent": S("指数", "AQAB"),
    },
    ["algorithm", "publicKey"],
    "密码加密公钥",
)

REQ_LOGIN = O(
    {
        "username": S("用户名（注册时须 >= 3 字符）", "legion7"),
        "passwordCipher": S("RSA-OAEP-256 加密后的密码密文（base64）", "Q2lwaGVyVGV4dEJhc2U2NA=="),
        "captchaId": S("滑块挑战 id", "c1f0a4e2b7d94f0c8a3e5d6b7c8d9e0f"),
        "captchaOffset": S("滑块拖动偏移量（字符串或数字）", "73"),
    },
    ["username", "passwordCipher", "captchaId", "captchaOffset"],
    "登录请求体",
    {
        "username": "legion7",
        "passwordCipher": "Q2lwaGVyVGV4dEJhc2U2NA==",
        "captchaId": "c1f0a4e2b7d94f0c8a3e5d6b7c8d9e0f",
        "captchaOffset": "73",
    },
)

REQ_REGISTER = O(
    {
        "username": S("用户名（>= 3 字符，唯一）", "legion7"),
        "passwordCipher": S("RSA-OAEP-256 加密后的密码密文（base64）", "Q2lwaGVyVGV4dEJhc2U2NA=="),
        "cityName": S("首城名称，缺省 \"新城\"", "罗马城"),
        "troopAbbr": S("部队简称，缺省 \"部\"", "罗马"),
        "captchaId": S("滑块挑战 id", "c1f0a4e2b7d94f0c8a3e5d6b7c8d9e0f"),
        "captchaOffset": S("滑块拖动偏移量", "73"),
    },
    ["username", "passwordCipher", "captchaId", "captchaOffset"],
    "注册请求体",
    {
        "username": "legion7",
        "passwordCipher": "Q2lwaGVyVGV4dEJhc2U2NA==",
        "cityName": "罗马城",
        "troopAbbr": "罗马",
        "captchaId": "c1f0a4e2b7d94f0c8a3e5d6b7c8d9e0f",
        "captchaOffset": "73",
    },
)

AUTH_RESULT = O(
    {
        "token": S("JWT，放入 Authorization: Bearer <token>", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJwbGF5ZXI6MTQifQ.sig"),
        "playerId": L("玩家 id", 14),
    },
    ["token", "playerId"],
    "登录/注册结果",
    {"token": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJwbGF5ZXI6MTQifQ.sig", "playerId": 14},
)

REGISTER_RESULT = O(
    {
        "playerId": L("玩家 id", 14),
        "token": S("JWT", "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJwbGF5ZXI6MTQifQ.sig"),
    },
    ["playerId", "token"],
    "注册结果",
    {"playerId": 14, "token": "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJwbGF5ZXI6MTQifQ.sig"},
)

OK_TEXT = O({"ok": B("是否成功", True)}, ["ok"], "简单确认", {"ok": True})
MESSAGE_ONLY = O({"message": S("提示语", "已更新")}, ["message"], "仅提示语", {"message": "已更新"})

# --------------------------------------------------------------------------
# 城市
# --------------------------------------------------------------------------
CITY_SUMMARY = O(
    {
        "id": L("城市 id", 5),
        "name": S("城市名", "罗马城"),
        "tileId": L("所在地块 id", 2412),
        "tileX": I("地图 X", 24),
        "tileY": I("地图 Y", 12),
        "townhallLevel": I("市政厅等级", 6),
        "factoryLevel": I("兵工厂等级", 4),
        "labLevel": I("研究所等级", 3),
    },
    ["id", "name", "tileId", "tileX", "tileY", "townhallLevel", "factoryLevel", "labLevel"],
    "城市摘要（GET /api/cities 元素）",
    {"id": 5, "name": "罗马城", "tileId": 2412, "tileX": 24, "tileY": 12, "townhallLevel": 6, "factoryLevel": 4, "labLevel": 3},
)

BUILDING_INFO = O(
    {
        "id": L("建筑实例 id", 91),
        "type": I("建筑配置 id", 101),
        "name": S("建筑名", "农田"),
        "kind": S("类型：townhall/res/free/wall/...", "res"),
        "desc": S("描述", "产出粮食，需要劳动力"),
        "level": I("当前等级", 7),
        "workPop": L("占用人口（res = workerBase + workerPer*(level-1)）", 320),
        "neededPop": L("resource 专属：需要人口，等于 workPop", 320),
        "fullRate": L("resource 专属：满负荷每小时产量", 5400),
        "nextFullRate": L("resource 专属：下一等级满负荷产量", 6100),
        "rate": L("resource 专属：当前实际产量", 4720),
        "rateBase": L("配置原值", 900),
        "ratePer": L("配置原值", 320),
        "capBase": L("配置原值", 20000),
        "capPer": L("配置原值", 8000),
        "workerBase": L("配置原值", 120),
        "workerPer": L("配置原值", 40),
        "upgradingTo": I("升级中：目标等级（与 nextCost 二选一）", 8),
        "finishAt": TMS("升级完成时间"),
        "nextCost": COST4,
        "raceBuildCostMult": N("种族建造成本系数", 1.0),
        "nextTimeSec": I("下一级耗时（秒），满级为 0", 420),
        "reason": {"type": "string", "nullable": True, "description": "不可升级原因，可升级时为 null", "example": None},
    },
    ["id", "type", "name", "kind", "level"],
    "城市内建筑（GET /api/cities/{id}/detail 的 buildings 元素）",
)

TOWNHALL_INFO = O(
    {
        "level": I("市政厅等级", 6),
        "upgradingTo": I("升级中：目标等级", 7),
        "finishAt": TMS("升级完成时间"),
        "nextCost": COST4,
        "raceBuildCostMult": N("种族成本系数", 1.0),
        "nextTimeSec": I("耗时（秒）", 1800),
        "reason": {"type": "string", "nullable": True, "example": None},
        "canUpgrade": B("是否可升级（reason == null）", True),
    },
    ["level"],
    "市政厅状态：升级中返回 {level,upgradingTo,finishAt}，空闲返回 {level,nextCost,nextTimeSec,reason,canUpgrade}",
)

BUILDABLE_INFO = O(
    {
        "type": I("建筑配置 id", 101),
        "name": S("建筑名", "农田"),
        "kind": S("类型", "res"),
        "desc": S("描述", "产出粮食"),
        "cost": COST4,
        "raceBuildCostMult": N("种族成本系数", 1.0),
        "timeSec": I("建造耗时（秒）", 120),
        "workerNeed": L("需要人口", 120),
        "canBuild": B("是否可建（reason == null）", True),
        "reason": {"type": "string", "nullable": True, "example": None},
    },
    ["type", "name", "kind", "cost", "timeSec", "canBuild"],
    "可建造列表元素",
)

STORE_SLOTS = O(
    {
        "free": O({"used": I(None, 4), "total": I(None, 36)}, ["used", "total"]),
        "res": O({"used": I(None, 6), "total": I(None, 32)}, ["used", "total"]),
    },
    ["free", "res"],
    "地块槽位",
    {"free": {"used": 4, "total": 36}, "res": {"used": 6, "total": 32}},
)

BUILD_SLOTS = O(
    {
        "used": I(None, 2),
        "total": I(None, 3),
        "base": I(None, 2),
        "boost": I("道具加成槽位数", 1),
        "boostUntil": {"type": "integer", "format": "int64", "nullable": True, "example": None},
    },
    ["used", "total", "base", "boost"],
    "建造队列槽位",
    {"used": 2, "total": 3, "base": 2, "boost": 1, "boostUntil": None},
)

GARRISON_UNIT = O(
    {"unitType": I("兵种 id（1-20）", 3), "name": S("兵种名", "长枪兵"), "count": L("数量", 420), "food": L("每小时耗粮", 210)},
    ["unitType", "name", "count", "food"],
    "驻军兵种（含耗粮）",
    {"unitType": 3, "name": "长枪兵", "count": 420, "food": 210},
)

TRAINING_ITEM = O(
    {"unitType": I("兵种 id", 3), "name": S("兵种名", "长枪兵"), "count": L("数量", 80), "finishAt": TMS("完成时间")},
    ["unitType", "name", "count", "finishAt"],
    "训练队列元素",
    {"unitType": 3, "name": "长枪兵", "count": 80, "finishAt": 1765436000000},
)

RATES = O(
    {
        "food": L("净产（满仓时可能 <=0）", 5230),
        "stone": L(None, 1180),
        "oil": L(None, 640),
        "rare": L(None, 90),
        "gold": L("税收减去军官俸禄", 260),
        "foodProduce": L("毛产", 6400),
        "foodConsumption": L("毛耗", 1170),
    },
    ["food", "stone", "oil", "rare", "gold", "foodProduce", "foodConsumption"],
    "每小时速率",
    {"food": 5230, "stone": 1180, "oil": 640, "rare": 90, "gold": 260, "foodProduce": 6400, "foodConsumption": 1170},
)

AT_CAP = O(
    {"food": B(None, False), "stone": B(None, False), "oil": B(None, True), "rare": B(None, False), "gold": B(None, False)},
    ["food", "stone", "oil", "rare", "gold"],
)

RATES_DETAIL = O(
    {
        "base": ref("RateBase"),
        "mayorFactor": N("市长系数", 1.08),
        "tech": ref("RateMult"),
        "wild": ref("RateWildPct"),
        "raceFactor": N("种族系数", 1.1),
        "raceName": S("种族名，未选为 \"\"", "罗马"),
        "atCap": AT_CAP,
        "storageTech": N("仓储科技系数", 1.15),
        "foodConsume": L("总耗粮", 1170),
        "popFood": L("人口耗粮", 640),
        "cityGarrisonFood": L("城内驻军耗粮", 320),
        "cityGarrisonUnits": A(ref("GarrisonUnit")),
        "trainingQueue": A(ref("TrainingQueueItem")),
        "fieldGarrisonFood": L("野地驻军耗粮", 210),
        "fieldGarrisonUnits": A(ref("GarrisonUnit")),
        "officerGold": L("军官俸禄", 40),
    },
    ["base", "mayorFactor", "tech", "wild", "raceFactor", "raceName", "atCap", "storageTech", "foodConsume"],
    "产量明细（面板展示用）：base 为基础产量，tech 为科技系数，wild 为野地加成百分比整数",
)

CITY_DETAIL = O(
    {
        "id": L("城市 id", 5),
        "name": S("城市名", "罗马城"),
        "tileId": L("地块 id", 2412),
        "tileX": I(None, 24),
        "tileY": I(None, 12),
        "townhallLevel": I(None, 6),
        "taxRate": I("税率，0/5/10/15/20/25", 10),
        "resources": RESOURCES,
        "caps": ref("Caps"),
        "rates": RATES,
        "ratesDetail": RATES_DETAIL,
        "population": L("总人口", 1480),
        "workingPop": L("工作人口", 1120),
        "idlePop": L("闲置人口", 360),
        "laborRatio": N("劳动力比例（0-1）", 0.7568),
        "storeFoodPct": I("粮食入库比例", 60),
        "storeStonePct": I("石头入库比例", 20),
        "storeOilPct": I("石油入库比例", 10),
        "storeRarePct": I("稀有入库比例", 10),
        "popCap": L("人口上限", 2600),
        "popGrowthPct": I("人口增长百分比", 10),
        "wallBroken": B("城墙是否被破", False),
        "buildings": A(ref("BuildingInfo")),
        "townhall": ref("TownhallInfo"),
        "slots": ref("SlotInfo"),
        "buildSlots": ref("BuildSlots"),
        "buildable": A(ref("BuildableInfo")),
        "buildableReason": {"type": "string", "nullable": True, "description": "整体不可建造原因", "example": None},
    },
    ["id", "name", "tileId", "tileX", "tileY", "townhallLevel", "taxRate", "resources", "caps", "rates", "ratesDetail"],
    "城市详情（GET /api/cities/{id}/detail 的 data）",
)

TAX_RESULT = O(
    {
        "id": L("城市 id", 5),
        "taxRate": I("新税率", 15),
        "goldPerHour": L("每小时金币", 390),
        "popGrowthPct": I("人口增长百分比", 5),
    },
    ["id", "taxRate", "goldPerHour", "popGrowthPct"],
    "设置税率结果",
    {"id": 5, "taxRate": 15, "goldPerHour": 390, "popGrowthPct": 5},
)

FINISH_AT = O({"finishAt": TMS("完成时间")}, ["finishAt"], "任务已入队，返回完成时间", {"finishAt": 1765436000000})

DOWNGRADE_RESULT = O(
    {
        "id": L("建筑 id", 91),
        "name": S("建筑名", "农田"),
        "level": I("降级后等级", 6),
        "demolished": B("是否被拆除", False),
        "message": S("提示", "已降级至 6 级"),
    },
    ["id", "name", "level", "demolished", "message"],
)

STORAGE_RATIO_RESULT = O(
    {
        "message": S("提示", "入库比例已更新"),
        "storeFoodPct": I(None, 60),
        "storeStonePct": I(None, 20),
        "storeOilPct": I(None, 10),
        "storeRarePct": I(None, 10),
    },
    ["message", "storeFoodPct", "storeStonePct", "storeOilPct", "storeRarePct"],
)

REQ_SET_TAX = O({"taxRate": I("税率，必须为 0/5/10/15/20/25", 15, enum=[0, 5, 10, 15, 20, 25])}, ["taxRate"], "设置税率", {"taxRate": 15})
REQ_BUILD = O({"buildingType": I("建筑配置 id", 101)}, ["buildingType"], "建造建筑", {"buildingType": 101})
REQ_UPGRADE_BUILD = O(
    {
        "cityId": L("城市 id（部分实现从路径取，此字段可省略）", 5),
        "buildingId": L("建筑实例 id（可省略）", 91),
    },
    None,
    "升级建筑：路径参数已给出 id 与 buildingId，body 可为空对象",
    {},
)
REQ_WORKERS = O({"workPop": L("分配人口", 320)}, ["workPop"], "分配工人（当前版本返回 3001 状态冲突）", {"workPop": 320})
REQ_STORAGE_RATIO = O(
    {"food": I(None, 60), "stone": I(None, 20), "oil": I(None, 10), "rare": I(None, 10)},
    ["food", "stone", "oil", "rare"],
    "入库比例，四项之和必须为 100",
    {"food": 60, "stone": 20, "oil": 10, "rare": 10},
)

# --------------------------------------------------------------------------
# 生产 / 兵种
# --------------------------------------------------------------------------
TROOP = O(
    {
        "id": I("兵种 id（1-20）", 3),
        "name": S("名称", "长枪兵"),
        "alias": S("简称", "枪"),
        "lore": S("背景描述", "手持长枪的步兵，克制骑兵"),
        "desc": S("功能描述", "前期主力，性价比高"),
        "category": I("兵种类别", 1),
        "hp": L(None, 120),
        "armor": L(None, 30),
        "atk": L(None, 55),
        "speed": L(None, 12),
        "range": L(None, 1),
        "load": L("装载量", 40),
        "foodPerUnit": L("每小时耗粮", 1),
        "buildSec": L("训练耗时（秒）", 24),
        "vsAir": L(None, 40),
        "vsGround": L(None, 55),
        "vsSea": L(None, 10),
        "vsFort": L(None, 20),
        "cost": O(
            {"stone": L(None, 60), "oil": L(None, 20), "rare": L(None, 0), "pop": L(None, 1)},
            ["stone", "oil", "rare", "pop"],
            "训练成本",
        ),
        "unlocked": B("是否已解锁", True),
        "reason": {"type": "string", "nullable": True, "example": None},
        "factoryReq": I("所需兵工厂等级", 3),
    },
    ["id", "name", "cost", "unlocked"],
    "兵种定义（GET /api/cities/{id}/production 的 troops 元素）",
    {
        "id": 3,
        "name": "长枪兵",
        "alias": "枪",
        "desc": "前期主力，性价比高",
        "category": 1,
        "hp": 120,
        "armor": 30,
        "atk": 55,
        "speed": 12,
        "range": 1,
        "load": 40,
        "foodPerUnit": 1,
        "buildSec": 24,
        "cost": {"stone": 60, "oil": 20, "rare": 0, "pop": 1},
        "unlocked": True,
        "reason": None,
        "factoryReq": 3,
    },
)

PRODUCTION_ORDER = O(
    {"id": L("订单 id", 77), "name": S("兵种名", "长枪兵"), "unitType": I(None, 3), "count": L(None, 50), "finishAt": TMS()},
    ["id", "name", "count", "finishAt"],
)

FACTORY_QUEUE = O(
    {
        "id": L("兵工厂实例 id", 12),
        "level": I("兵工厂等级", 4),
        "cap": L("该厂产能上限", 120),
        "used": L("已占用产能", 80),
        "orders": A(ref("ProductionOrder")),
    },
    ["id", "level", "cap", "used", "orders"],
    "兵工厂队列",
)

UNIT_PAIR = O({"unittype": I("兵种 id", 3), "unitcount": L("数量", 420)}, ["unittype", "unitcount"], "现有兵力（全小写字段名）")

PRODUCTION_VIEW = O(
    {
        "factoryLevel": I("兵工厂等级", 4),
        "factories": A(ref("FactoryQueue")),
        "troops": A(ref("Troop")),
        "units": A(ref("UnitPair")),
        "idlePop": L("闲置人口", 360),
        "hqLevel": I("远征营地等级", 3),
        "unitCap": L("兵力上限", 5200),
        "resources": RESOURCES,
    },
    ["factoryLevel", "factories", "troops", "units", "idlePop", "hqLevel", "unitCap", "resources"],
    "生产面板（GET /api/cities/{id}/production）",
)

REQ_PRODUCTION_CREATE = O(
    {
        "unitType": I("兵种 id（1-20），必填", 3, minimal=1, maximal=20),
        "count": L("数量 > 0", 50, mi=1),
        "factoryId": {"type": "integer", "format": "int64", "nullable": True, "description": "指定兵工厂 id，null 表示自动分配", "example": 12},
    },
    ["unitType", "count"],
    "征兵",
    {"unitType": 3, "count": 50, "factoryId": None},
)

REQ_PRODUCTION_RAPID = O(
    {"unitType": I("兵种 id", 3, minimal=1, maximal=20), "count": L("数量 > 0", 200, mi=1)},
    ["unitType", "count"],
    "快速征兵（消耗金币加速，按空闲槽位并行）",
    {"unitType": 3, "count": 200},
)

RAPID_RESULT = O(
    {"orders": I("并行订单数", 3), "totalCount": L("总数量", 200), "perSlot": L("每槽数量", 67)},
    ["orders", "totalCount", "perSlot"],
    "快速征兵结果",
    {"orders": 3, "totalCount": 200, "perSlot": 67},
)

REALLOCATE_RESULT = O(
    {"moved": I("重新分配的订单数", 2), "factories": I("达到兵工厂数", 3), "message": S("提示", "已重新调配 2 个订单")},
    ["moved", "factories", "message"],
)

REQ_DISBAND = O(
    {"unitType": I("兵种 id", 3, minimal=1, maximal=20), "count": L("解散数量 > 0", 20, mi=1)},
    ["unitType", "count"],
    "解散部队（返还人口）",
    {"unitType": 3, "count": 20},
)

DISBAND_RESULT = O(
    {"unitType": I(None, 3), "count": L(None, 20), "popReturned": L("返还人口", 20)},
    ["unitType", "count", "popReturned"],
    {"unitType": 3, "count": 20, "popReturned": 20},
)

# --------------------------------------------------------------------------
# 地图
# --------------------------------------------------------------------------
JEWEL_CANDIDATE = O(
    {
        "type": I("宝石类型 id", 2),
        "name": S("名称", "蓝宝石"),
        "icon": S("图标", "jewel-blue"),
        "desc": S("描述", "稀有度 2"),
        "price": L("售价（金币）", 800),
    },
    ["type", "name", "icon", "price"],
)

MAP_TILE = O(
    {
        "id": L("地块 id", 2412),
        "x": I(None, 24),
        "y": I(None, 12),
        "terrain": I("地形 id", 3),
        "level": I("地块等级", 4),
        "status": I("状态：0 空闲 / 1 已占 / 2 野地…", 1),
        "ownerCityId": {"type": "integer", "format": "int64", "nullable": True, "example": 5},
        "cityName": {"type": "string", "nullable": True, "example": "罗马城"},
        "playerId": {"type": "integer", "format": "int64", "nullable": True, "example": 14},
        "playerName": {"type": "string", "nullable": True, "example": "legion7"},
        "townhallLevel": {"type": "integer", "nullable": True, "example": 6},
        "power": {"type": "integer", "format": "int64", "nullable": True, "example": 1280},
        "nextDecayAt": {
            "type": "string",
            "nullable": True,
            "format": "date-time",
            "description": "下一衰减时间，ISO-8601 带 6 位小数 Z（与其它时间戳不同，本字段是字符串）",
            "example": "2026-12-11T04:00:00.000000Z",
        },
        "bonus": {
            "allOf": [ref("ResourcesFour")],
            "nullable": True,
            "description": "野地资源加成",
        },
        "jewelCandidates": {"allOf": [A(ref("JewelCandidate"))], "nullable": True},
        "defenderTech": I("守军科技等级", 2),
        "defenderMaxTypes": I("守军最多兵种数", 3),
        "defenderMinCount": L(None, 120),
        "defenderMaxCount": L(None, 480),
    },
    ["id", "x", "y", "terrain", "level", "status"],
    "地图地块（GET /api/map/tiles 元素）",
    {
        "id": 2412,
        "x": 24,
        "y": 12,
        "terrain": 3,
        "level": 4,
        "status": 1,
        "ownerCityId": 5,
        "cityName": "罗马城",
        "playerId": 14,
        "playerName": "legion7",
        "townhallLevel": 6,
        "power": 1280,
        "nextDecayAt": "2026-12-11T04:00:00.000000Z",
        "bonus": {"food": 1200, "stone": 400, "oil": 120, "rare": 20},
        "jewelCandidates": None,
        "defenderTech": 2,
        "defenderMaxTypes": 3,
        "defenderMinCount": 120,
        "defenderMaxCount": 480,
    },
)

MAP_CITY = O(
    {
        "cityId": L(None, 5),
        "cityName": S(None, "罗马城"),
        "playerId": L(None, 14),
        "playerName": S(None, "legion7"),
        "tileId": L(None, 2412),
        "x": I(None, 24),
        "y": I(None, 12),
        "townhallLevel": I(None, 6),
        "power": L(None, 1280),
    },
    ["cityId", "cityName", "playerId", "tileId", "x", "y", "townhallLevel", "power"],
    "地图城市标记（GET /api/map/cities 元素）",
    {"cityId": 5, "cityName": "罗马城", "playerId": 14, "playerName": "legion7", "tileId": 2412, "x": 24, "y": 12, "townhallLevel": 6, "power": 1280},
)

# --------------------------------------------------------------------------
# 野地
# --------------------------------------------------------------------------
WILDLAND_GARRISON_UNIT = O({"unitType": I(None, 3), "name": S(None, "长枪兵"), "count": L(None, 120)}, ["unitType", "count"])

WILDLAND_COLLECT = O(
    {
        "startAt": TMS("开始采集时间"),
        "elapsedSec": L("已采集秒数", 3600),
        "credited": L("已入账数量", 480),
        "W": L("木材/粮食档位（后端内部字段）", 1200),
        "L": L(None, 400),
        "W2": L(None, 0),
        "N": L(None, 120),
        "R": L(None, 20),
        "Lg": L("宝石概率档位", 0),
        "keys": S("资源键顺序", "food,stone,oil,rare"),
        "projectedTotal": L("预计总产出", 2400),
        "projectedPer": L("每小时产出", 1200),
        "officerId": {"type": "integer", "format": "int64", "nullable": True, "example": 31},
        "officerName": {"type": "string", "nullable": True, "example": "马克西姆斯"},
        "capped": B("是否达上限", False),
    },
    ["startAt", "elapsedSec", "credited"],
    "野地采集进度",
)

WILDLAND_GARRISON = O(
    {
        "expeditionId": L("驻守远征 id", 512),
        "units": A(ref("WildlandGarrisonUnit")),
        "resources": RESOURCES,
        "officer": {"type": "object", "nullable": True, "additionalProperties": True, "description": "军官快照或 null"},
        "collecting": B(None, True),
        "collect": {"allOf": [ref("WildlandCollect")], "nullable": True},
    },
    ["expeditionId", "units"],
    "野地驻守信息",
)

WILDLAND_ITEM = O(
    {
        "tileId": L("地块 id", 2412),
        "x": I(None, 24),
        "y": I(None, 12),
        "terrain": I("地形 id", 3),
        "terrainName": S("地形名", "森林"),
        "level": I("地块等级", 4),
        "nextDecayAt": {"type": "string", "nullable": True, "format": "date-time", "example": "2026-12-11T04:00:00.000000Z"},
        "cityId": L("所属城市 id（野地归属城市）", 5),
        "cityName": S("城市名", "罗马城"),
        "bonus": {"allOf": [ref("ResourcesFour")], "nullable": True},
        "garrison": A(ref("WildlandGarrison")),
        "hasGarrison": B(None, True),
        "collecting": B(None, True),
        "jewelCandidates": {"allOf": [A(ref("JewelCandidate"))], "nullable": True},
    },
    ["tileId", "x", "y", "terrain", "terrainName", "level", "cityId", "cityName"],
    "我的野地（GET /api/wildlands 的 wildlands 元素）",
    {
        "tileId": 2412,
        "x": 24,
        "y": 12,
        "terrain": 3,
        "terrainName": "森林",
        "level": 4,
        "nextDecayAt": "2026-12-11T04:00:00.000000Z",
        "cityId": 5,
        "cityName": "罗马城",
        "bonus": {"food": 1200, "stone": 400, "oil": 120, "rare": 20},
        "garrison": [],
        "hasGarrison": False,
        "collecting": False,
        "jewelCandidates": None,
    },
)

WILDLAND_CITY = O(
    {"id": L(None, 5), "name": S(None, "罗马城"), "townhallLevel": I(None, 6), "count": I("该城野地数", 3), "cap": I("上限", 8)},
    ["id", "name", "count"],
)

WILDLAND_VIEW = O(
    {"total": I("野地总数", 3), "cities": A(ref("WildlandCitySummary")), "wildlands": A(ref("WildlandItem"))},
    ["total", "cities", "wildlands"],
    "我的野地总览（GET /api/wildlands）",
)

ABANDON_RESULT = O({"tileId": L(None, 2412), "released": B("是否已释放", True)}, ["tileId", "released"], "放弃野地结果", {"tileId": 2412, "released": True})

COLLECT_START_RESULT = O(
    {
        "tileId": L(None, 2412),
        "expeditionId": L(None, 512),
        "collecting": B(None, True),
        "collect": ref("WildlandCollect"),
    },
    ["tileId", "expeditionId", "collecting"],
    "开始采集结果",
)

JEWEL_ROLL = O(
    {
        "index": I("第几次摇奖", 0),
        "hours": L("折算小时", 1),
        "hit": B("是否命中", False),
        "jewel": {"allOf": [ref("Jewel")], "nullable": True},
    },
    ["index", "hours", "hit"],
    "采集摇奖明细",
)

COLLECT_STOP_RESULT = O(
    {
        "tileId": L(None, 2412),
        "expeditionId": L(None, 512),
        "collecting": B(None, False),
        "resources": RESOURCES,
        "jewels": A(ref("Jewel")),
        "jewelElapsedHours": L("计入摇奖的小时数", 2),
        "jewelRollCount": I("摇奖次数", 2),
        "jewelHitCount": I("命中次数", 0),
        "jewelRolls": A(ref("JewelRollDetail")),
        "jewelGuaranteed": B("是否触发保底", False),
        "jewelGuaranteedJewel": {"allOf": [ref("Jewel")], "nullable": True},
    },
    ["tileId", "expeditionId", "collecting", "resources"],
    "停止采集结果（含宝石摇奖明细）",
)

FOUND_CITY_RESULT = O(
    {
        "cityId": L("新城市 id", 9),
        "name": S("城市名", "新城"),
        "tileId": L(None, 2311),
        "food": L(None, 5000),
        "stone": L(None, 3000),
        "oil": L(None, 1000),
        "rare": L(None, 100),
    },
    ["cityId", "name", "tileId"],
    "建城结果",
)

REQ_COLLECT = O(
    {
        "expeditionId": {"type": "integer", "format": "int64", "nullable": True, "description": "指定驻守远征；省略则自动选择", "example": 512},
        "officerId": {"type": "integer", "format": "int64", "nullable": True, "description": "指定军官", "example": 31},
    },
    None,
    "开始/停止采集的请求体（两个字段都可省略）",
    {"expeditionId": 512, "officerId": None},
)

REQ_FOUND_CITY = O(
    {
        "name": {"type": "string", "nullable": True, "description": "新城名称，省略用默认", "example": "新城"},
        "troopAbbr": {"type": "string", "nullable": True, "description": "部队简称", "example": "部"},
    },
    None,
    "建城请求体",
    {"name": "新城", "troopAbbr": "部"},
)

# --------------------------------------------------------------------------
# 远征 / 战报
# --------------------------------------------------------------------------
HQ_EXPEDITION = O(
    {
        "id": L("远征 id", 512),
        "type": I("类型：1 侦察 / 2 采集 / 3 攻占 / 4 支援…", 2),
        "status": I("状态", 2),
        "fromX": I(None, 24),
        "fromY": I(None, 12),
        "fromCityName": S(None, "罗马城"),
        "toX": I(None, 31),
        "toY": I(None, 18),
        "toTerrainName": S(None, "森林"),
        "toStatus": I("目标地块状态", 0),
        "toLabel": S("目标标签", "森林 Lv.4 (31,18)"),
        "toCityName": {"type": "string", "nullable": True, "example": None},
        "units": O({}, addl=L("兵种 id -> 数量"), desc="出兵编成，键为兵种 id 字符串", example={"3": 420, "7": 60}),
        "departAt": TMS("出发时间"),
        "endAt": TMS("返回时间（预计/实际）"),
        "canRetreat": B("是否可撤退", True),
        "phantom": {"type": "object", "nullable": True, "additionalProperties": True, "description": "幻影出征附加信息"},
    },
    ["id", "type", "status", "fromX", "fromY", "toX", "toY", "units", "departAt", "endAt", "canRetreat"],
    "远征营地条目（GET /api/expeditions/active 的 expeditions 元素）",
    {
        "id": 512,
        "type": 2,
        "status": 2,
        "fromX": 24,
        "fromY": 12,
        "fromCityName": "罗马城",
        "toX": 31,
        "toY": 18,
        "toTerrainName": "森林",
        "toStatus": 0,
        "toLabel": "森林 Lv.4 (31,18)",
        "toCityName": None,
        "units": {"3": 420, "7": 60},
        "departAt": 1765420000000,
        "endAt": 1765456000000,
        "canRetreat": True,
        "phantom": None,
    },
)

EXPEDITION_ACTIVE = O(
    {
        "hqLevel": I("远征营地等级", 3),
        "slots": I("远征槽位", 4),
        "occupied": I("已用槽位", 1),
        "expeditions": A(ref("HqExpedition")),
    },
    ["hqLevel", "slots", "occupied", "expeditions"],
    "远征面板（GET /api/expeditions/active）",
    {"hqLevel": 3, "slots": 4, "occupied": 1, "expeditions": []},
)

EXPEDITION_PREVIEW = O(
    {
        "oilCost": L("石油消耗", 120),
        "arriveAt": TMS("到达时间"),
        "marchSec": L("行军秒数", 360),
        "load": L("装载量", 1200),
        "slowest": B("是否按最慢兵种", False),
        "target": {"type": "object", "additionalProperties": True, "description": "目标地块信息"},
        "duplicate": B("是否已有同目标远征", False),
    },
    None,
    "远征预演（POST /api/expeditions/preview），字段以后端实际返回为准",
)

EXPEDITION_CREATE_RESULT = O(
    {
        "expeditionId": L("新远征 id", 512),
        "oilCost": L(None, 120),
        "arriveAt": TMS(),
        "marchSec": L(None, 360),
        "duplicate": B("幂等命中", False),
    },
    None,
    "创建远征结果",
)

REQ_EXPEDITION_PREVIEW = O(
    {
        "cityId": L("出发城市 id", 5),
        "toTileId": L("目标地块 id", 2311),
        "units": O({}, addl=L("兵种 id -> 数量"), desc="出兵编成", example={"3": 420, "7": 60}),
        "officerId": {"type": "integer", "format": "int64", "nullable": True, "example": 31},
        "slowest": B("按最慢兵种计算", False),
    },
    ["cityId", "toTileId", "units"],
    "远征预演请求体",
    {"cityId": 5, "toTileId": 2311, "units": {"3": 420, "7": 60}, "officerId": 31, "slowest": False},
)

REQ_EXPEDITION_CREATE = O(
    {
        "type": I("远征类型", 2),
        "cityId": L("出发城市 id", 5),
        "toTileId": L("目标地块 id", 2311),
        "units": O({}, addl=L("兵种 id -> 数量"), desc="出兵编成"),
        "cargo": O({}, addl=L("资源名 -> 数量"), desc="随军物资（运输用）", example={"food": 2000}),
        "officerId": {"type": "integer", "format": "int64", "nullable": True, "example": 31},
        "idempotentKey": S("幂等键，重复提交返回同一远征", "exp-1765420000-5-2311"),
        "formationId": I("阵型 id（0-8）", 1),
    },
    ["type", "cityId", "toTileId", "units", "idempotentKey"],
    "创建远征请求体",
)

REQ_REPORT_COMMAND = O(
    {
        "commands": A(
            O(
                {
                    "troopType": I("兵种 id", 3),
                    "action": S("指令：ADVANCE/HOLD/BACK/TARGET", "ADVANCE", enum=["ADVANCE", "HOLD", "BACK", "TARGET"]),
                    "targetType": {"type": "string", "nullable": True, "description": "TARGET 时的目标类型", "example": "ENEMY"},
                },
                ["troopType", "action"],
            )
        )
    },
    ["commands"],
    "战斗指令请求体",
    {"commands": [{"troopType": 3, "action": "ADVANCE"}, {"troopType": 7, "action": "TARGET", "targetType": "ENEMY"}]},
)

COMMAND_RESULT = O(
    {
        "ok": B("是否接受", True),
        "reason": {"type": "string", "nullable": True, "description": "拒绝原因", "example": None},
        "queued": B("是否入队下一轮", True),
        "phase": S("当前阶段", "ROUND"),
        "nextRoundAt": {"type": "integer", "format": "int64", "nullable": True, "example": 1765432600000},
    },
    ["ok"],
    "战斗指令结果；战斗不存在时返回 {ok:false, reason:\"战斗已结束或不存在\"}",
    {"ok": True, "reason": None, "queued": True, "phase": "ROUND", "nextRoundAt": 1765432600000},
)

REPORT_ITEM = O(
    {
        "id": L("战报 id", 9931),
        "type": I("战报类型", 2),
        "createdAt": TMS("创建时间（可能为 0）"),
        "payload": O(
            {},
            addl=None,
            desc="战报主体：expeditionId/tileX/tileY/tileLevel/winner/totalRounds/panels/rounds/lossReport/attacker/defender/loot/drops/intel/live 等，见 BattleReport",
            example={
                "expeditionId": 512,
                "tileX": 31,
                "tileY": 18,
                "tileLevel": 4,
                "pvp": False,
                "winner": "ATTACKER",
                "totalRounds": 8,
                "attacker": [],
                "defender": [],
                "loot": {"food": 3200, "stone": 1500, "oil": 400, "rare": 30},
                "drops": [],
                "live": False,
            },
        ),
    },
    ["id", "type", "createdAt", "payload"],
    "战报条目（GET /api/reports 元素）",
    {
        "id": 9931,
        "type": 2,
        "createdAt": 1765431000000,
        "payload": {
            "expeditionId": 512,
            "tileX": 31,
            "tileY": 18,
            "tileLevel": 4,
            "pvp": False,
            "winner": "ATTACKER",
            "totalRounds": 8,
            "loot": {"food": 3200, "stone": 1500, "oil": 400, "rare": 30},
            "live": False,
        },
    },
)

LIVE_BATTLE = O(
    {
        "status": S("BATTLE/QUEUED/FINISHED", "BATTLE", enum=["BATTLE", "QUEUED", "FINISHED"]),
        "phase": S("阶段", "ROUND"),
        "prepSeconds": I("准备秒数", 30, minimal=0),
        "roundSeconds": I("每轮秒数", 15, minimal=0),
        "readyAt": TMS(),
        "nextRoundAt": {"type": "integer", "format": "int64", "nullable": True, "example": 1765432600000},
        "queuePosition": I("排队位置", 0),
        "round": I("当前轮次", 3),
        "maxRounds": I("最大轮次", 12),
        "winner": {"type": "string", "nullable": True, "example": None},
        "privacyHidden": B(None, False),
        "pvp": B(None, True),
        "viewerSide": S("观察方：ATTACKER/DEFENDER", "ATTACKER"),
        "state": {"type": "object", "nullable": True, "additionalProperties": True, "description": "战斗快照"},
    },
    ["status", "phase", "round", "maxRounds"],
    "实时战斗视图（GET /api/reports/{id}/live）",
)

# --------------------------------------------------------------------------
# 科技 / 防御
# --------------------------------------------------------------------------
TECH_ITEM = O(
    {
        "id": I("科技配置 id", 12),
        "name": S("科技名", "农业改良"),
        "category": I("分类", 1),
        "effect": S("效果说明", "粮食产量 +10%"),
        "level": I("当前等级", 2),
        "capLevel": I("等级上限", 10),
        "effectiveLevel": I("生效等级（含种族加成）", 3),
        "effectiveReason": S("生效等级说明", "种族加成 +1"),
        "queued": B("是否在研", False),
        "canResearch": B("是否可研究", True),
        "reason": {"type": "string", "nullable": True, "example": None},
        "nextCost": {
            "allOf": [
                O(
                    {
                        "food": L(None, 0),
                        "stone": L(None, 2400),
                        "oil": L(None, 800),
                        "rare": L(None, 60),
                        "gold": L(None, 180),
                        "timeSec": I("耗时（秒）", 900),
                    },
                    ["timeSec"],
                )
            ],
            "nullable": True,
            "description": "下一级成本，满级为 null",
        },
    },
    ["id", "name", "category", "level", "capLevel", "canResearch"],
    "科技条目（GET /api/cities/{id}/tech 的 techs 元素）",
    {
        "id": 12,
        "name": "农业改良",
        "category": 1,
        "effect": "粮食产量 +10%",
        "level": 2,
        "capLevel": 10,
        "effectiveLevel": 3,
        "effectiveReason": "种族加成 +1",
        "queued": False,
        "canResearch": True,
        "reason": None,
        "nextCost": {"food": 0, "stone": 2400, "oil": 800, "rare": 60, "gold": 180, "timeSec": 900},
    },
)

TECH_PROJECT = O(
    {"id": L("项目 id", 441), "techId": I("科技 id", 12), "name": S("科技名", "农业改良"), "targetLevel": I("目标等级", 3), "finishAt": TMS()},
    ["id", "techId", "name", "targetLevel", "finishAt"],
    "研究项目",
)

TECH_VIEW = O(
    {
        "labLevel": I("研究所等级", 3),
        "slots": I("研究槽位", 1),
        "projects": A(ref("TechProject")),
        "techs": A(ref("TechItem")),
        "gold": L("金币", 1560),
        "raceTechCostMult": N("种族科技成本系数（部分种族才有）", 1.0),
        "raceTechSpeedMult": N("种族科技速度系数（部分种族才有）", 1.0),
        "raceName": S("种族名", "罗马"),
    },
    ["labLevel", "slots", "projects", "techs", "gold"],
    "科技面板（GET /api/cities/{id}/tech）",
)

DEFENSE_WEAPON = O(
    {
        "id": I("防御武器 id", 4),
        "name": S("名称", "弩炮"),
        "desc": S("描述", "固定防御，射程 3"),
        "space": I("占位空间", 2),
        "hp": L(None, 800),
        "armor": L(None, 40),
        "atk": L(None, 120),
        "range": L(None, 3),
        "vsAir": L(None, 60),
        "vsGround": L(None, 120),
        "vsSea": L(None, 0),
        "buildSec": L(None, 300),
        "cost": O({"stone": L(None, 900), "oil": L(None, 300), "rare": L(None, 30)}, ["stone", "oil", "rare"]),
        "count": I("已有数量", 6),
    },
    ["id", "name", "space", "cost", "count"],
    "防御武器定义",
)

DEFENSE_ORDER = O(
    {"id": L("订单 id", 88), "weapon": I("武器 id", 4), "name": S("武器名", "弩炮"), "count": I(None, 2), "finishAt": TMS()},
    ["id", "weapon", "count", "finishAt"],
)

DEFENSE_VIEW = O(
    {
        "wallLevel": I("城墙等级", 5),
        "space": L("防御空间上限", 20),
        "used": L("已用空间", 12),
        "weapons": A(ref("DefenseWeapon")),
        "orders": A(ref("DefenseOrder")),
        "resources": O({"stone": L(None, 64200), "oil": L(None, 31250), "rare": L(None, 8100)}, ["stone", "oil", "rare"]),
    },
    ["wallLevel", "space", "used", "weapons", "orders", "resources"],
    "防御面板（GET /api/defense?cityId=）",
)

REQ_DEFENSE_BUILD = O(
    {
        "cityId": L("城市 id", 5),
        "weapon": I("武器 id", 4),
        "count": I("数量 > 0", 2, minimal=1),
    },
    ["cityId", "weapon", "count"],
    "建造防御武器",
    {"cityId": 5, "weapon": 4, "count": 2},
)

# --------------------------------------------------------------------------
# 阵型
# --------------------------------------------------------------------------
FORMATION_INFO = O(
    {
        "id": I("阵型 id", 2),
        "name": S("阵型名", "雁行阵"),
        "learned": B("是否已学会", True),
        "level": I("等级", 2),
        "maxLevel": I("满级", 5),
        "effect": S("当前效果", "全军攻击 +6%"),
        "nextEffect": {"type": "string", "nullable": True, "example": "全军攻击 +8%"},
        "bigNames": A(S(), "大槽位兵种名"),
        "smallNames": A(S(), "小槽位兵种名"),
        "speedMod": N("行军速度修正", 1.0),
    },
    ["id", "name", "learned", "level", "maxLevel", "effect"],
    "阵型定义",
)

FORMATION_VIEW = O(
    {
        "learned": A(ref("FormationInfo")),
        "all": A(ref("FormationInfo")),
        "slots": I("已用主动槽", 2),
        "used": I("已学阵型数", 2),
        "maxLevel": I("等级上限", 5),
        "scroll": L("阵型卷轴数量", 3),
        "book": L("阵型书数量", 1),
    },
    ["learned", "all", "slots", "used"],
    "阵型面板（GET /api/formations）",
)

FORMATION_RESULT = O(
    {
        "message": S("提示", "已学会雁行阵"),
        "learned": O({"id": I(None, 2), "name": S(None, "雁行阵"), "level": I(None, 1)}, ["id", "name", "level"]),
        "forgotten": {"type": "object", "nullable": True, "additionalProperties": True, "description": "被替换掉的阵型"},
    },
    ["message", "learned"],
    "学习/升级阵型结果",
)

REQ_FORMATION_SPECIFIC = O(
    {"formationId": I("要学习的阵型 id", 2), "replaceId": I("被替换的阵型 id", 1)},
    ["formationId", "replaceId"],
    "学习指定阵型（槽位满时必须给 replaceId）",
    {"formationId": 2, "replaceId": 1},
)

REQ_FORMATION_UPGRADE = O({"formationId": I("阵型 id", 2)}, ["formationId"], "升级阵型", {"formationId": 2})

# --------------------------------------------------------------------------
# 军官
# --------------------------------------------------------------------------
OFFICER_SKILL = O({"name": S("技能名", "强攻"), "level": I("等级", 2)}, ["name", "level"], "军官技能")

OFFICER_BUSY = O(
    {
        "expeditionId": L(None, 512),
        "type": I("远征类型", 2),
        "typeName": S(None, "采集"),
        "status": I(None, 2),
        "statusName": S(None, "行军中"),
        "tileId": L(None, 2311),
        "tileX": {"type": "integer", "nullable": True, "example": 31},
        "tileY": {"type": "integer", "nullable": True, "example": 18},
        "destination": S(None, "森林 Lv.4 (31,18)"),
        "departAt": {"type": "integer", "format": "int64", "nullable": True},
        "arriveAt": {"type": "integer", "format": "int64", "nullable": True},
        "endAt": {"type": "integer", "format": "int64", "nullable": True},
        "label": S("展示文案", "采集中，剩余 1h20m"),
    },
    ["expeditionId", "type", "label"],
    "军官忙碌信息",
)

OFFICER = O(
    {
        "id": L("军官 id", 31),
        "name": S("姓名", "马克西姆斯"),
        "nickname": {"type": "string", "nullable": True, "example": None},
        "star": I("星级", 3),
        "typeName": S("类型", "军事"),
        "level": I("等级", 12),
        "exp": L("经验", 4200),
        "expNeed": L("升级所需经验", 6000),
        "logi": I("后勤", 45),
        "logiCap": I("后勤上限", 60),
        "mil": I("军事", 78),
        "milCap": I("军事上限", 90),
        "scholar": I("学识", 30),
        "scholarCap": I("学识上限", 50),
        "poge": O(
            {
                "logi": O({"extra": I(None, 2), "quota": I(None, 20)}, ["extra", "quota"]),
                "mil": O({"extra": I(None, 4), "quota": I(None, 30)}, ["extra", "quota"]),
                "scholar": O({"extra": I(None, 1), "quota": I(None, 10)}, ["extra", "quota"]),
            },
            ["logi", "mil", "scholar"],
            "破格配额",
        ),
        "mayorSince": {"type": "integer", "format": "int64", "nullable": True},
        "mayor": B("是否市长", False),
        "busy": {"allOf": [ref("OfficerBusyInfo")], "nullable": True},
        "busyInfo": {"allOf": [ref("OfficerBusyInfo")], "nullable": True},
        "recruitCost": {"type": "object", "nullable": True, "additionalProperties": True, "description": "招募成本（学院/酒馆返回）"},
        "skills": A(ref("OfficerSkill")),
    },
    ["id", "name", "star", "level", "mil", "logi", "scholar"],
    "军官（AcademyView/StaffView 的 officers 元素）",
    {
        "id": 31,
        "name": "马克西姆斯",
        "nickname": None,
        "star": 3,
        "typeName": "军事",
        "level": 12,
        "exp": 4200,
        "expNeed": 6000,
        "logi": 45,
        "logiCap": 60,
        "mil": 78,
        "milCap": 90,
        "scholar": 30,
        "scholarCap": 50,
        "mayor": False,
        "busy": None,
        "skills": [{"name": "强攻", "level": 2}],
    },
)

ACADEMY_VIEW = O(
    {
        "academyLevel": I("学院等级", 3),
        "capacity": I("军官容量", 8),
        "freeRefresh": I("免费刷新次数", 1),
        "refreshCost": {"type": "object", "nullable": True, "additionalProperties": True, "description": "刷新成本"},
        "autoRefreshAt": {"type": "integer", "format": "int64", "nullable": True},
        "gold": L(None, 1560),
        "officers": A(ref("Officer")),
    },
    ["academyLevel", "capacity", "officers"],
    "学院面板（GET /api/cities/{id}/officers/academy）",
)

STAFF_VIEW = O(
    {
        "staffLevel": I("幕府等级", 3),
        "capacity": I("容量", 6),
        "used": I("已用", 4),
        "mayorOfficerId": {"type": "integer", "format": "int64", "nullable": True, "example": 31},
        "officers": A(ref("Officer")),
    },
    ["staffLevel", "capacity", "used", "officers"],
    "幕府面板（GET /api/cities/{id}/officers/staff）",
)

TRANSFER_DEST = O(
    {
        "id": L(None, 9),
        "name": S(None, "亚历山大城"),
        "tileId": L(None, 2311),
        "staffLevel": I(None, 2),
        "capacity": I(None, 6),
        "used": I(None, 2),
        "free": I("剩余空位", 4),
    },
    ["id", "name", "free"],
    "调动目标城市",
)

OFFICER_TRANSFER_VIEW = O(
    {
        "cityId": L(None, 5),
        "cityName": S(None, "罗马城"),
        "staffLevel": I(None, 3),
        "capacity": I(None, 6),
        "used": I(None, 4),
        "officers": A(ref("Officer")),
        "destinations": A(ref("OfficerTransferDestination")),
    },
    ["cityId", "officers", "destinations"],
    "军官调动面板（GET /api/cities/{id}/officers/transfer-options）",
)

REQ_OFFICER_TRANSFER = O({"toCityId": L("目标城市 id", 9)}, ["toCityId"], "调动军官", {"toCityId": 9})
REQ_OFFICER_NICKNAME = O(
    {"nickname": {"type": "string", "nullable": True, "description": "新昵称，空/null 表示清除", "example": "大元帅"}},
    None,
    "设置军官昵称",
    {"nickname": "大元帅"},
)
REQ_OFFICER_USE_ITEM = O(
    {
        "itemType": I("道具类型 id", 31),
        "attr": S("属性：mil/logi/scholar", "mil", enum=["mil", "logi", "scholar"]),
        "skillId": {"type": "integer", "format": "int64", "nullable": True, "description": "技能书指定技能", "example": None},
    },
    ["itemType", "attr"],
    "对军官使用道具",
    {"itemType": 31, "attr": "mil", "skillId": None},
)

SWAP_SKILL_RESULT = O(
    {
        "message": S("提示", "已更换技能"),
        "removed": {"type": "object", "nullable": True, "additionalProperties": True},
        "gained": {"type": "object", "nullable": True, "additionalProperties": True},
    },
    ["message"],
    "更换技能结果",
)

# --------------------------------------------------------------------------
# 道具 / 宝石
# --------------------------------------------------------------------------
ITEM_SLOT = O(
    {
        "type": I("道具类型 id", 31),
        "category": I("分类", 1),
        "name": S("名称", "资源箱（小）"),
        "icon": S("图标", "item-box"),
        "desc": S("描述", "打开获得随机资源"),
        "count": L("数量", 5),
    },
    ["type", "name", "icon", "count"],
    "背包道具（GET /api/items 元素）",
    {"type": 31, "category": 1, "name": "资源箱（小）", "icon": "item-box", "desc": "打开获得随机资源", "count": 5},
)

ITEM_QUEUE = O(
    {
        "targetType": I("目标类型", 1),
        "targetId": L("目标 id", 91),
        "label": S("展示文案", "农田 Lv.7 升级中"),
        "finishAt": TMS(),
        "remainingSec": L("剩余秒数", 420),
    },
    ["targetType", "targetId", "label", "finishAt", "remainingSec"],
    "可加速队列（GET /api/items/queues 元素）",
)

ITEMS_QUEUE_RESULT = A(ref("ItemQueue"))

REQ_ITEM_USE = O(
    {
        "cityId": L("城市 id（多数道具需要）", 5),
        "itemType": I("道具类型 id", 31),
        "count": I("使用数量", 1, minimal=1),
        "x": {"type": "integer", "nullable": True, "description": "迁城类道具的目标坐标", "example": None},
        "y": {"type": "integer", "nullable": True, "example": None},
        "raceId": {"type": "integer", "nullable": True, "description": "换族令使用", "example": None},
        "targetType": {"type": "string", "nullable": True, "description": "加速类道具的目标类型"},
        "targetId": {"type": "integer", "format": "int64", "nullable": True, "description": "加速类道具的目标 id"},
        "jewelType": {"type": "integer", "nullable": True, "description": "宝石相关道具"},
    },
    ["cityId", "itemType"],
    "使用道具（不同道具读取不同附加字段）",
    {"cityId": 5, "itemType": 31, "count": 1},
)

JEWEL = O(
    {
        "type": I("宝石类型 id", 2),
        "name": S("名称", "蓝宝石"),
        "icon": S("图标", "jewel-blue"),
        "desc": S("描述", "可用于晋升官职"),
        "price": L("售价（金币）", 800),
        "count": L("持有数量", 12),
    },
    ["type", "name", "price", "count"],
    "宝石（GET /api/jewels 元素）",
    {"type": 2, "name": "蓝宝石", "icon": "jewel-blue", "desc": "可用于晋升官职", "price": 800, "count": 12},
)

JEWEL_LOG = O(
    {
        "id": L(None, 771),
        "tileId": L(None, 2311),
        "terrain": S("地形", "森林"),
        "startAt": TMS(),
        "endAt": TMS(),
        "elapsedHours": L(None, 2),
        "rollCount": I(None, 2),
        "hitCount": I(None, 0),
        "guaranteed": B(None, False),
        "detail": A(ref("JewelRollDetail")),
    },
    ["id", "tileId", "startAt", "endAt"],
    "采集摇奖记录（GET /api/jewels/collect-logs 元素）",
)

# --------------------------------------------------------------------------
# 医院 / 交易
# --------------------------------------------------------------------------
HOSPITAL_LOSS = O(
    {
        "troopType": I("兵种 id", 3),
        "name": S("兵种名", "长枪兵"),
        "count": L("损失数量", 60),
        "goldPerUnit": L("单价金币", 8),
        "gold": L("总价", 480),
        "lastLostAt": TMS(),
    },
    ["troopType", "count", "goldPerUnit", "gold"],
    "伤员（损失）条目",
    {"troopType": 3, "name": "长枪兵", "count": 60, "goldPerUnit": 8, "gold": 480, "lastLostAt": 1765430000000},
)

HOSPITAL_VIEW = O(
    {
        "cityId": L(None, 5),
        "hospitalLevel": I("医院等级", 3),
        "techLevel": I("医疗科技等级", 2),
        "ratePct": I("治疗费率（%）", 50),
        "windowHours": I("可治疗时间窗（小时）", 24),
        "losses": A(ref("HospitalLoss")),
        "totalGold": L("总费用", 480),
        "gold": L("持有金币", 1560),
        "canHeal": B("是否可治疗", True),
        "reason": {"type": "string", "nullable": True, "example": None},
    },
    ["cityId", "hospitalLevel", "ratePct", "losses", "totalGold", "canHeal"],
    "医院面板（GET /api/cities/{id}/hospital）",
)

TRADE_RESOURCE = O(
    {
        "type": S("资源键", "food", enum=["food", "stone", "oil", "rare"]),
        "name": S("资源名", "粮食"),
        "icon": S("图标", "res-food"),
        "amount": L("城内存量", 128400),
        "price": L("基准价", 2),
        "buyPrice": L("买入价", 2),
        "sellPrice": L("卖出价", 1),
        "netPrice": L("显示价", 2),
    },
    ["type", "name", "price", "buyPrice", "sellPrice"],
    "可交易资源行",
    {"type": "food", "name": "粮食", "icon": "res-food", "amount": 128400, "price": 2, "buyPrice": 2, "sellPrice": 1, "netPrice": 2},
)

TRADE_JEWEL = O(
    {
        "type": I("宝石类型", 2),
        "name": S("名称", "蓝宝石"),
        "icon": S("图标", "jewel-blue"),
        "count": L("持有数量", 12),
        "price": L("基准价", 800),
        "netPrice": L("净售价", 760),
    },
    ["type", "name", "count", "price"],
    "可售宝石行",
)

TRADE_ORDER = O(
    {
        "id": L("订单 id", 2201),
        "orderType": S("订单类型", "RESOURCE_BUY", enum=["RESOURCE_BUY", "RESOURCE_SELL", "JEWEL_SELL"]),
        "resourceType": S("资源键", "food"),
        "jewelType": {"type": "integer", "nullable": True, "example": None},
        "name": S("物品名", "粮食"),
        "icon": S("图标", "res-food"),
        "quantity": L("数量", 5000),
        "goldAmount": L("金币金额", 10000),
        "status": S("状态", "QUEUED", enum=["QUEUED", "DELIVERING"]),
        "createdAt": TMS(),
        "deliverAt": {"type": "integer", "format": "int64", "nullable": True},
    },
    ["id", "orderType", "name", "quantity", "goldAmount", "status", "createdAt"],
    "交易订单",
)

TRADE_VIEW = O(
    {
        "level": I("贸易所等级", 3),
        "slots": I("订单槽位", 4),
        "used": I("已用槽位", 1),
        "deliveryLines": I("配送线路数", 2),
        "delivering": I("配送中", 1),
        "gold": L(None, 1560),
        "food": L(None, 128400),
        "stone": L(None, 64200),
        "oil": L(None, 31250),
        "rare": L(None, 8100),
        "resources": A(ref("TradeResource")),
        "jewels": A(ref("TradeJewel")),
        "orders": A(ref("TradeOrder")),
        "now": TMS("当前服务器时间"),
    },
    ["level", "slots", "used", "gold", "resources", "jewels", "orders", "now"],
    "贸易面板（GET /api/cities/{id}/trade）",
)

REQ_TRADE_CREATE = O(
    {
        "side": S("方向：BUY 买入资源 / SELL 卖出资源 / JEWEL_SELL 卖宝石", "BUY", enum=["BUY", "SELL", "JEWEL_SELL"]),
        "resource": {"type": "string", "nullable": True, "description": "side 为 BUY/SELL 时必填", "example": "food"},
        "jewelType": {"type": "integer", "nullable": True, "description": "side 为 JEWEL_SELL 时必填", "example": None},
        "quantity": L("数量（整数，> 0）", 5000, mi=1),
    },
    ["side", "quantity"],
    "下单交易",
    {"side": "BUY", "resource": "food", "quantity": 5000},
)

TRADE_CREATE_RESULT = O(
    {
        "orderId": L("订单 id", 2201),
        "orderType": S(None, "RESOURCE_BUY"),
        "quantity": L(None, 5000),
        "goldAmount": L(None, 10000),
        "deliverAt": {"type": "integer", "format": "int64", "nullable": True},
        "gold": L("下单后金币", 2560),
        "message": S(None, "订单已创建"),
    },
    None,
    "下单结果（字段以后端实际返回为准）",
)

# --------------------------------------------------------------------------
# 签到 / 官职 / 种族
# --------------------------------------------------------------------------
SIGNIN_REWARD = O(
    {
        "itemType": I("道具类型 id", 31),
        "count": L("数量", 1),
        "label": S("展示文案", "资源箱 ×1"),
        "name": {"type": "string", "nullable": True, "example": "资源箱（小）"},
        "icon": {"type": "string", "nullable": True, "example": "item-box"},
    },
    ["itemType", "count", "label"],
    "签到奖励",
)

SIGNIN_DAILY = O(
    {"itemType": I(None, 31), "label": S(None, "资源箱 ×1"), "randomized": B("是否随机档位", False)},
    ["itemType", "label"],
    "每日签到奖励规则",
)

SIGNIN_MILESTONE = O(
    {
        "day": I("里程碑天数", 7),
        "claimed": B("已领取", False),
        "unlocked": B("已解锁", True),
        "rewards": A(ref("SignInReward")),
    },
    ["day", "claimed", "unlocked", "rewards"],
    "里程碑",
)

SIGNIN_STATUS = O(
    {
        "today": S("今日（yyyy-MM-dd，是字符串）", "2026-12-10", fmt="date"),
        "signedToday": B("今日是否已签", False),
        "cycle": I("当前周期（第几天）", 3),
        "cycleDays": I("周期长度", 7),
        "cycleDaysMax": I("周期上限", 7),
        "totalDays": L("累计签到天数", 17),
        "lastSignDate": {"type": "string", "nullable": True, "description": "上次签到日期 yyyy-MM-dd", "example": "2026-12-09"},
        "daily": A(ref("SignInDailyRule")),
        "registration": A(ref("SignInReward")),
        "milestones": A(ref("SignInMilestone")),
        "rewards": {"allOf": [A(ref("SignInReward"))], "nullable": True, "description": "刚刚签到获得的奖励（POST 返回时出现）"},
    },
    ["today", "signedToday", "cycle", "cycleDays", "totalDays", "daily", "milestones"],
    "签到面板（GET /api/signin；POST 额外返回 rewards）",
    {
        "today": "2026-12-10",
        "signedToday": False,
        "cycle": 3,
        "cycleDays": 7,
        "cycleDaysMax": 7,
        "totalDays": 17,
        "lastSignDate": "2026-12-09",
        "daily": [{"itemType": 31, "label": "资源箱 ×1", "randomized": False}],
        "registration": [],
        "milestones": [],
        "rewards": None,
    },
)

_SR_PROPS = dict(SIGNIN_STATUS["properties"])
_SR_PROPS["rewards"] = A(ref("SignInReward"), "本次签到实际获得的奖励（POST /api/signin 返回时非 null）")
SIGNIN_RESULT = O(
    _SR_PROPS,
    ["today", "signedToday", "cycle", "cycleDays", "totalDays", "daily", "milestones", "rewards"],
    "签到结果（POST /api/signin）：在签到面板基础上额外返回本次获得的 rewards",
    {
        "today": "2026-12-10",
        "signedToday": True,
        "cycle": 3,
        "cycleDays": 7,
        "cycleDaysMax": 7,
        "totalDays": 18,
        "lastSignDate": "2026-12-10",
        "daily": [{"itemType": 31, "label": "资源箱 ×1", "randomized": False}],
        "registration": [],
        "milestones": [{"day": 7, "claimed": False, "unlocked": True, "rewards": []}],
        "rewards": [{"itemType": 31, "count": 1, "label": "资源箱 ×1", "name": "资源箱（小）", "icon": "item-box"}],
    },
)

RANK_COST = O(
    {
        "type": I("宝石类型 id", 2),
        "name": S("宝石名", "蓝宝石"),
        "icon": S("图标", "jewel-blue"),
        "need": L("需要数量", 10),
        "owned": L("持有数量", 12),
        "enough": B("是否足够", True),
    },
    ["type", "name", "need", "owned", "enough"],
    "晋升成本项",
)

RANK_INFO = O(
    {
        "code": I("品级编码", 3),
        "name": S("品级名", "骑士"),
        "citySlots": I("可占城市数", 3),
    },
    ["code", "name", "citySlots"],
    "品级定义（RankView.ranks 元素）",
    {"code": 3, "name": "骑士", "citySlots": 3},
)

RANK_VIEW = O(
    {
        "rankCode": I("当前品级", 3),
        "rankName": S("当前品级名", "骑士"),
        "citySlots": I("当前可占城市数", 3),
        "cityCount": I("已占城市数", 2),
        "maxRank": I("最高品级", 9),
        "nextRankCode": {"type": "integer", "nullable": True, "example": 4},
        "nextRankName": {"type": "string", "nullable": True, "example": "男爵"},
        "nextCitySlots": {"type": "integer", "nullable": True, "example": 4},
        "citySlotGain": {"type": "integer", "nullable": True, "example": 1},
        "rewardText": {"type": "string", "nullable": True, "example": "解锁第 4 座城市"},
        "cost": A(ref("RankCost")),
        "canPromote": B("是否可晋升", False),
        "reason": {"type": "string", "nullable": True, "example": "蓝宝石不足"},
        "ranks": A(ref("RankInfo")),
    },
    ["rankCode", "rankName", "citySlots", "cityCount", "maxRank", "cost", "canPromote", "ranks"],
    "官职面板（GET /api/rank；POST /api/rank/promote 返回晋升后的同一结构）",
    {
        "rankCode": 3,
        "rankName": "骑士",
        "citySlots": 3,
        "cityCount": 2,
        "maxRank": 9,
        "nextRankCode": 4,
        "nextRankName": "男爵",
        "nextCitySlots": 4,
        "citySlotGain": 1,
        "rewardText": "解锁第 4 座城市",
        "cost": [{"type": 2, "name": "蓝宝石", "icon": "jewel-blue", "need": 10, "owned": 12, "enough": True}],
        "canPromote": True,
        "reason": None,
        "ranks": [],
    },
)

RACE_INFO = O(
    {
        "id": I("种族 id", 1),
        "key": S("键", "rome"),
        "name": S("名称", "罗马"),
        "color": S("颜色", "#c0392b"),
        "desc": S("描述", "步兵与防御见长"),
        "counters": I("克制种族 id", 3),
        "counterName": S("克制种族名", "迦太基"),
        "branch": I("分支", 0),
        "branchName": S("分支名", "步兵"),
        "bonusTexts": A(S(), "加成描述"),
        "selected": B("是否已选", False),
    },
    ["id", "name", "desc", "bonusTexts", "selected"],
    "种族定义",
    {
        "id": 1,
        "key": "rome",
        "name": "罗马",
        "color": "#c0392b",
        "desc": "步兵与防御见长",
        "counters": 3,
        "counterName": "迦太基",
        "branch": 0,
        "branchName": "步兵",
        "bonusTexts": ["步兵攻击 +10%", "建造速度 +5%"],
        "selected": True,
    },
)

RACE_VIEW = O(
    {
        "races": A(ref("RaceInfo")),
        "selectedId": {"type": "integer", "nullable": True, "description": "已选种族 id，未选为 null", "example": 1},
        "eligible": B("是否可免费选择", True),
        "needChoice": B("是否必须选择", False),
        "changeItemId": I("换族令道具 id", 41),
        "unlockTownhallLevel": I("解锁所需市政厅等级", 3),
    },
    ["races", "selectedId", "eligible", "needChoice", "changeItemId", "unlockTownhallLevel"],
    "种族面板（GET /api/race；POST /api/race/choose 返回同一结构）",
    {
        "races": [],
        "selectedId": 1,
        "eligible": True,
        "needChoice": False,
        "changeItemId": 41,
        "unlockTownhallLevel": 3,
    },
)

REQ_RACE_CHOOSE = O({"raceId": I("种族 id", 1, minimal=1)}, ["raceId"], "选择种族（首次免费且仅一次）", {"raceId": 1})

# --------------------------------------------------------------------------
# 排行榜 / 公告
# --------------------------------------------------------------------------
POWER_ROW = O(
    {
        "rank": I("名次", 1),
        "playerId": L(None, 14),
        "username": S(None, "legion7"),
        "raceId": {"type": "integer", "nullable": True, "example": 1},
        "raceName": {"type": "string", "nullable": True, "example": "罗马"},
        "raceKey": {"type": "string", "nullable": True, "example": "rome"},
        "cityCount": {"type": "integer", "nullable": True, "example": 2},
        "power": L("总战力", 128000),
        "army": L(None, 64000),
        "tech": L(None, 18000),
        "defense": L(None, 22000),
        "officer": L(None, 16000),
        "formation": L(None, 8000),
        "me": B("是否本人", False),
    },
    ["rank", "playerId", "username", "power"],
    "战力榜行（GET /api/leaderboard/power 的 list 元素）",
    {
        "rank": 1,
        "playerId": 14,
        "username": "legion7",
        "raceId": 1,
        "raceName": "罗马",
        "raceKey": "rome",
        "cityCount": 2,
        "power": 128000,
        "army": 64000,
        "tech": 18000,
        "defense": 22000,
        "officer": 16000,
        "formation": 8000,
        "me": True,
    },
)

OFFICIAL_ROW = O(
    {
        "rank": I(None, 2),
        "playerId": L(None, 21),
        "username": S(None, "caesar"),
        "raceId": {"type": "integer", "nullable": True, "example": 2},
        "raceName": {"type": "string", "nullable": True, "example": "迦太基"},
        "raceKey": {"type": "string", "nullable": True, "example": "carthage"},
        "cityCount": {"type": "integer", "nullable": True, "example": 3},
        "rankCode": I("品级编码", 4),
        "rankName": S("品级名", "男爵"),
        "power": L(None, 96000),
        "me": B(None, False),
    },
    ["rank", "playerId", "username", "rankCode", "rankName", "power"],
    "官职榜行（GET /api/leaderboard/official 的 list 元素）",
    {
        "rank": 2,
        "playerId": 21,
        "username": "caesar",
        "raceId": 2,
        "raceName": "迦太基",
        "raceKey": "carthage",
        "cityCount": 3,
        "rankCode": 4,
        "rankName": "男爵",
        "power": 96000,
        "me": False,
    },
)

LIVE_POWER = O(
    {
        "power": L(None, 128000),
        "army": L(None, 64000),
        "tech": L(None, 18000),
        "defense": L(None, 22000),
        "officer": L(None, 16000),
        "formation": L(None, 8000),
    },
    ["power", "army", "tech", "defense", "officer", "formation"],
    "实时战力分解",
    {"power": 128000, "army": 64000, "tech": 18000, "defense": 22000, "officer": 16000, "formation": 8000},
)

LEADERBOARD_PAGE = O(
    {
        "page": I("页码", 1),
        "size": I("每页条数", 30),
        "total": L("总条数", 240),
        "list": A(ref("PowerRow")),
        "me": {
            "type": "object",
            "description": "我的名次与战力（对方榜为 null 字段）",
            "properties": {
                "rank": I(None, 37),
                "power": L(None, 128000),
                "live": ref("LivePower"),
            },
        },
    },
    ["page", "size", "total", "list"],
    "排行榜分页（GET /api/leaderboard/power）",
)

ANNOUNCEMENT_ATTACHMENT = O(
    {
        "type": I("附件类型（1 资源 / 2 道具 / 3 宝石）", 1),
        "count": L("数量", 5000),
        "key": {"type": "string", "nullable": True, "description": "资源键（type=1）", "example": "food"},
        "name": S("展示名", "粮食 ×5000"),
        "iconKind": S("图标类型", "res", enum=["res", "item", "jewel"]),
        "iconId": I("图标 id", 0),
        "itemType": {"type": "integer", "nullable": True, "example": None},
        "jewelType": {"type": "integer", "nullable": True, "example": None},
    },
    ["type", "count", "name", "iconKind"],
    "公告附件",
)

ANNOUNCEMENT_ITEM = O(
    {
        "id": L("玩家公告记录 id", 88),
        "announcementId": L("公告 id", 12),
        "title": S("标题", "开服活动"),
        "body": S("正文", "开服首周资源产出 +20%"),
        "attachments": A(ref("AnnouncementAttachment")),
        "publishAt": TMS("发布时间"),
        "expireAt": {"type": "integer", "format": "int64", "nullable": True, "example": 1766030000000},
        "read": B("已读", False),
        "claimed": B("已领取", False),
        "expired": B("已过期", False),
        "claimable": B("可领取", True),
        "claimedAt": {"type": "integer", "format": "int64", "nullable": True, "example": None},
    },
    ["id", "announcementId", "title", "body", "attachments", "publishAt", "read", "claimed", "expired", "claimable"],
    "公告条目（GET /api/announcements 的 items 元素）",
    {
        "id": 88,
        "announcementId": 12,
        "title": "开服活动",
        "body": "开服首周资源产出 +20%",
        "attachments": [
            {"type": 1, "count": 5000, "key": "food", "name": "粮食 ×5000", "iconKind": "res", "iconId": 0, "itemType": None, "jewelType": None}
        ],
        "publishAt": 1764910000000,
        "expireAt": 1766030000000,
        "read": False,
        "claimed": False,
        "expired": False,
        "claimable": True,
        "claimedAt": None,
    },
)

ANNOUNCEMENT_LIST = O(
    {"items": A(ref("AnnouncementItem")), "unread": I("未读数", 1)},
    ["items", "unread"],
    "公告列表（GET /api/announcements）",
    {"items": [], "unread": 1},
)

ANNOUNCEMENT_CLAIM = O(
    {
        "id": L(None, 88),
        "cityId": L("发放到的城市 id", 5),
        "rewards": A(O({}, addl=None, desc="奖励明细（道具/宝石）")),
        "food": L(None, 5000),
        "stone": L(None, 0),
        "oil": L(None, 0),
        "rare": L(None, 0),
        "gold": L(None, 0),
        "claimedAt": TMS(),
    },
    ["id", "rewards"],
    "领取公告奖励结果",
)

UNREAD_RESULT = O({"unread": I("未读数", 1)}, ["unread"], "未读数", {"unread": 1})

# --------------------------------------------------------------------------
# 幻影
# --------------------------------------------------------------------------
PHANTOM_STATUS = O(
    {
        "gameDay": S("游戏日（yyyy-MM-dd）", "2026-12-10", fmt="date"),
        "resetHour": I("重置小时", 4),
        "raceId": I("本日种族 id", 1),
        "raceName": S("本日种族名", "罗马"),
        "raceKey": {"type": "string", "nullable": True, "example": "rome"},
        "dailyAttempts": I("每日次数上限", 3),
        "used": I("已用次数", 1),
        "remaining": I("剩余次数", 2),
        "liveAttacks": I("进行中战斗数", 0),
        "liveDamage": L("进行中累计伤害", 0),
        "rank": I("我的名次（0 表示未上榜）", 12),
    },
    ["gameDay", "resetHour", "raceId", "dailyAttempts", "used", "remaining", "liveAttacks", "liveDamage"],
    "幻影状态（GET /api/phantom/status）",
    {
        "gameDay": "2026-12-10",
        "resetHour": 4,
        "raceId": 1,
        "raceName": "罗马",
        "raceKey": "rome",
        "dailyAttempts": 3,
        "used": 1,
        "remaining": 2,
        "liveAttacks": 0,
        "liveDamage": 0,
        "rank": 12,
    },
)

PHANTOM_START_RESULT = O(
    {
        "battleId": L("战斗 id", 3301),
        "reportId": L("战报 id", 9931),
        "gameDay": S(None, "2026-12-10"),
        "seq": I("当次序号", 2),
        "totalUnits": L("总兵力", 1200),
        "marchSec": L("行军秒数", 120),
        "limbTotal": L("部件总数", 64),
    },
    ["battleId", "reportId", "gameDay", "seq"],
    "发起幻影出征结果",
)

PHANTOM_RANK_ROW = O(
    {
        "rank": I(None, 1),
        "playerId": L(None, 14),
        "username": S(None, "legion7"),
        "attacks": I("攻击次数", 2),
        "damage": L("累计伤害", 482000),
        "battles": I("战斗数", 2),
        "me": B(None, True),
    },
    ["rank", "playerId", "username", "attacks", "damage"],
    "幻影排行行",
    {"rank": 1, "playerId": 14, "username": "legion7", "attacks": 2, "damage": 482000, "battles": 2, "me": True},
)

PHANTOM_RANK_PAGE = O(
    {
        "gameDay": S(None, "2026-12-10"),
        "page": I(None, 1),
        "size": I(None, 30),
        "total": L(None, 240),
        "list": A(ref("PhantomRankRow")),
        "me": {"allOf": [ref("PhantomRankRow")], "nullable": True},
    },
    ["gameDay", "page", "size", "total", "list"],
    "幻影排行榜（GET /api/phantom/rank）",
)

PHANTOM_CONFIG = O(
    {
        "dailyAttempts": I(None, 3),
        "resetHour": I(None, 4),
        "marchSec": L(None, 120),
        "returnMinSec": L(None, 60),
        "returnMaxSec": L(None, 300),
        "limbRatioPercent": I(None, 5),
        "limbMaxTotal": {"type": "integer", "nullable": True, "example": 64},
        "maxRounds": I(None, 12),
        "reviveAfterRounds": {"type": "integer", "nullable": True, "example": 3},
        "reviveBaseChancePercent": {"type": "integer", "nullable": True, "example": 30},
        "reviveChanceStepPercent": {"type": "integer", "nullable": True, "example": 10},
        "reflectStartRound": {"type": "integer", "nullable": True, "example": 6},
        "reflectChancePercent": {"type": "integer", "nullable": True, "example": 20},
        "reflectRatioPercent": {"type": "integer", "nullable": True, "example": 15},
        "participationRewards": A(O({}, addl=None, desc="参与奖励规则")),
        "rankRewards": A(
            O(
                {
                    "minRank": I(None, 1),
                    "maxRank": I(None, 3),
                    "rewards": A(O({}, addl=None, desc="奖励")),
                },
                ["minRank", "maxRank", "rewards"],
            )
        ),
    },
    ["dailyAttempts", "resetHour", "marchSec", "maxRounds"],
    "幻影配置（GET /api/phantom/config）",
)

REQ_PHANTOM_START = O(
    {
        "cityId": L("出发城市 id", 5),
        "units": O({}, addl=L("兵种 id -> 数量"), desc="出兵编成", example={"3": 600, "7": 200}),
        "officerId": {"type": "integer", "format": "int64", "nullable": True, "example": 31},
        "formationId": I("阵型 id（0-8）", 2),
    },
    ["cityId", "units"],
    "发起幻影出征",
    {"cityId": 5, "units": {"3": 600, "7": 200}, "officerId": 31, "formationId": 2},
)

HEALTH_RESULT = O(
    {
        "status": S("UP / DEGRADED", "UP", enum=["UP", "DEGRADED"]),
        "db": B("数据库是否可用", True),
        "engine": S("引擎", "rust"),
        "configVersion": S(None, "0.1.6"),
        "serverTime": TMS(),
    },
    ["status", "db", "engine"],
    "健康检查（注意：GET /api/health 直接返回本对象，不包 ApiEnvelope）",
    {"status": "UP", "db": True, "engine": "rust", "configVersion": "0.1.6", "serverTime": 1765432100123},
)


SCHEMAS = {
    "ApiEnvelope": API_ENVELOPE,
    "ErrorEnvelope": ERROR_ENVELOPE,
    "Resources": RESOURCES,
    "ResourcesFour": RESOURCES4,
    "Caps": CAPS,
    "RateBase": RATE_BASE,
    "RateMult": MULT4,
    "RateWildPct": WILD_PCT,
    "Cost4": COST4,
    "CaptchaChallenge": CAPTCHA_CHALLENGE,
    "PasswordKeyResponse": PUBLIC_KEY,
    "LoginRequest": REQ_LOGIN,
    "RegisterRequest": REQ_REGISTER,
    "LoginResult": AUTH_RESULT,
    "RegisterResult": REGISTER_RESULT,
    "OkResult": OK_TEXT,
    "MessageResult": MESSAGE_ONLY,
    "CitySummary": CITY_SUMMARY,
    "CityDetail": CITY_DETAIL,
    "BuildingInfo": BUILDING_INFO,
    "TownhallInfo": TOWNHALL_INFO,
    "BuildableInfo": BUILDABLE_INFO,
    "SlotInfo": STORE_SLOTS,
    "BuildSlots": BUILD_SLOTS,
    "GarrisonUnit": GARRISON_UNIT,
    "TrainingQueueItem": TRAINING_ITEM,
    "Rates": RATES,
    "AtCap": AT_CAP,
    "RatesDetail": RATES_DETAIL,
    "SetTaxRequest": REQ_SET_TAX,
    "SetTaxResult": TAX_RESULT,
    "BuildRequest": REQ_BUILD,
    "WorkersRequest": REQ_WORKERS,
    "StorageRatioRequest": REQ_STORAGE_RATIO,
    "StorageRatioResult": STORAGE_RATIO_RESULT,
    "DowngradeResult": DOWNGRADE_RESULT,
    "FinishAtResult": FINISH_AT,
    "Troop": TROOP,
    "FactoryQueue": FACTORY_QUEUE,
    "ProductionOrder": PRODUCTION_ORDER,
    "UnitPair": UNIT_PAIR,
    "ProductionView": PRODUCTION_VIEW,
    "ProductionCreateRequest": REQ_PRODUCTION_CREATE,
    "ProductionRapidRequest": REQ_PRODUCTION_RAPID,
    "RapidResult": RAPID_RESULT,
    "ReallocateResult": REALLOCATE_RESULT,
    "DisbandRequest": REQ_DISBAND,
    "DisbandResult": DISBAND_RESULT,
    "MapTile": MAP_TILE,
    "MapCity": MAP_CITY,
    "JewelCandidate": JEWEL_CANDIDATE,
    "WildlandItem": WILDLAND_ITEM,
    "WildlandCitySummary": WILDLAND_CITY,
    "WildlandView": WILDLAND_VIEW,
    "WildlandGarrison": WILDLAND_GARRISON,
    "WildlandGarrisonUnit": WILDLAND_GARRISON_UNIT,
    "WildlandCollect": WILDLAND_COLLECT,
    "JewelRollDetail": JEWEL_ROLL,
    "CollectStartRequest": REQ_COLLECT,
    "CollectStartResult": COLLECT_START_RESULT,
    "CollectStopResult": COLLECT_STOP_RESULT,
    "AbandonResult": ABANDON_RESULT,
    "FoundCityRequest": REQ_FOUND_CITY,
    "FoundCityResult": FOUND_CITY_RESULT,
    "ExpenditionActive": EXPEDITION_ACTIVE,
    "ExpeditionActive": EXPEDITION_ACTIVE,
    "HqExpedition": HQ_EXPEDITION,
    "ExpeditionPreviewRequest": REQ_EXPEDITION_PREVIEW,
    "ExpeditionPreview": EXPEDITION_PREVIEW,
    "ExpeditionCreateRequest": REQ_EXPEDITION_CREATE,
    "ExpeditionCreateResult": EXPEDITION_CREATE_RESULT,
    "ReportItem": REPORT_ITEM,
    "LiveBattleView": LIVE_BATTLE,
    "ReportCommandRequest": REQ_REPORT_COMMAND,
    "ReportCommandResult": COMMAND_RESULT,
    "TechItem": TECH_ITEM,
    "TechProject": TECH_PROJECT,
    "TechView": TECH_VIEW,
    "DefenseWeapon": DEFENSE_WEAPON,
    "DefenseOrder": DEFENSE_ORDER,
    "DefenseView": DEFENSE_VIEW,
    "DefenseBuildRequest": REQ_DEFENSE_BUILD,
    "FormationInfo": FORMATION_INFO,
    "FormationView": FORMATION_VIEW,
    "FormationResult": FORMATION_RESULT,
    "FormationSpecificRequest": REQ_FORMATION_SPECIFIC,
    "FormationUpgradeRequest": REQ_FORMATION_UPGRADE,
    "Officer": OFFICER,
    "OfficerSkill": OFFICER_SKILL,
    "OfficerBusyInfo": OFFICER_BUSY,
    "AcademyView": ACADEMY_VIEW,
    "StaffView": STAFF_VIEW,
    "OfficerTransferDestination": TRANSFER_DEST,
    "OfficerTransferView": OFFICER_TRANSFER_VIEW,
    "OfficerTransferRequest": REQ_OFFICER_TRANSFER,
    "OfficerNicknameRequest": REQ_OFFICER_NICKNAME,
    "OfficerUseItemRequest": REQ_OFFICER_USE_ITEM,
    "SwapSkillResult": SWAP_SKILL_RESULT,
    "ItemSlot": ITEM_SLOT,
    "ItemQueue": ITEM_QUEUE,
    "ItemUseRequest": REQ_ITEM_USE,
    "ItemUseResult": O(
        {},
        None,
        "道具使用结果：随道具不同返回 {message,rewards,resources,finishAt,units,...}",
        {
            "message": "已打开资源箱，获得粮食 ×5000",
            "rewards": [{"type": 1, "name": "粮食", "count": 5000}],
            "resources": {"food": 133400, "stone": 64200, "oil": 31250, "rare": 8100, "gold": 1560},
        },
    ),
    "Jewel": JEWEL,
    "JewelCollectLog": JEWEL_LOG,
    "HospitalView": HOSPITAL_VIEW,
    "HospitalLoss": HOSPITAL_LOSS,
    "TradeView": TRADE_VIEW,
    "TradeResource": TRADE_RESOURCE,
    "TradeJewel": TRADE_JEWEL,
    "TradeOrder": TRADE_ORDER,
    "TradeCreateRequest": REQ_TRADE_CREATE,
    "TradeCreateResult": TRADE_CREATE_RESULT,
    "SigninStatus": SIGNIN_STATUS,
    "SigninResult": SIGNIN_RESULT,
    "SignInReward": SIGNIN_REWARD,
    "SignInDailyRule": SIGNIN_DAILY,
    "SignInMilestone": SIGNIN_MILESTONE,
    "RankInfo": RANK_INFO,
    "RankView": RANK_VIEW,
    "RankCost": RANK_COST,
    "RaceInfo": RACE_INFO,
    "RaceView": RACE_VIEW,
    "RaceChooseRequest": REQ_RACE_CHOOSE,
    "PowerRow": POWER_ROW,
    "OfficialRow": OFFICIAL_ROW,
    "LivePower": LIVE_POWER,
    "LeaderboardPage": LEADERBOARD_PAGE,
    "AnnouncementItem": ANNOUNCEMENT_ITEM,
    "AnnouncementAttachment": ANNOUNCEMENT_ATTACHMENT,
    "AnnouncementList": ANNOUNCEMENT_LIST,
    "AnnouncementClaimResult": ANNOUNCEMENT_CLAIM,
    "UnreadResult": UNREAD_RESULT,
    "PhantomStatus": PHANTOM_STATUS,
    "PhantomStartRequest": REQ_PHANTOM_START,
    "PhantomStartResult": PHANTOM_START_RESULT,
    "PhantomRankRow": PHANTOM_RANK_ROW,
    "PhantomRankPage": PHANTOM_RANK_PAGE,
    "PhantomConfig": PHANTOM_CONFIG,
    "HealthResult": HEALTH_RESULT,
}
