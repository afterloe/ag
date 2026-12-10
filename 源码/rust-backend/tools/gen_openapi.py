# -*- coding: utf-8 -*-
"""生成 assets/openapi.json（OpenAPI 3.0.3）。

数据来源：
  * crates/ag-server/src/main.rs 中 Router::new() 显式注册的路由；
  * 各模块 routes()（production/signin/rank/race/jewel/leaderboard/defense/
    expedition_ops/formation/hospital/item/officer/phantom/tech/trade/wildland_ops）；
  * 响应字段取自各 handler 的 json! 输出、CONTRACT.md 与 frontend/src/api/game.ts。

用法：
    python tools/gen_openapi.py            # 写入 assets/openapi.json
    python tools/gen_openapi.py --check    # 只校验不写文件
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)

from openapi_schemas import SCHEMAS, ref, O, A, I, L, S, B, N  # noqa: E402

CONFIG_VERSION = "0.1.6"
SERVER_TIME = 1765432100123
BEARER = [{"bearerAuth": []}]
PUBLIC = []

# 顺序即文档页左侧的 tag 顺序
TAGS = [
    ("system", "系统", "健康检查等运维接口"),
    ("auth", "鉴权", "验证码、注册、登录、登出（均免鉴权）"),
    ("city", "城市", "城市列表/详情、税率、建筑、人口分配、仓储比例"),
    ("production", "生产", "征兵、快速征兵、产能调配、解散、取消订单"),
    ("map", "地图", "地块与城市标记查询"),
    ("wildland", "野地", "我的野地、放弃、采集、建城"),
    ("expedition", "远征", "远征预演/创建/营地/撤退"),
    ("report", "战报", "战报列表、实时战斗、战斗指令"),
    ("tech", "科技", "科技面板、开始研究、取消研究"),
    ("defense", "防御", "防御面板、建造防御武器、取消订单"),
    ("formation", "阵型", "阵型面板、学习、指定学习、升级"),
    ("officer", "军官", "学院、招募、幕府、调动、市长、昵称、道具、技能、遣散"),
    ("item", "道具", "背包、可加速队列、使用道具"),
    ("jewel", "宝石", "宝石库存与采集摇奖记录"),
    ("hospital", "医院", "伤员面板与一键治疗"),
    ("trade", "贸易", "贸易面板、下单、取消订单"),
    ("signin", "签到", "签到面板与领取"),
    ("rank", "官职", "官职面板与晋升"),
    ("race", "种族", "种族面板与选择"),
    ("leaderboard", "排行榜", "战力榜、官职榜、我的战力"),
    ("announcement", "公告", "公告列表、未读数、已读、领奖"),
    ("phantom", "幻影", "幻影状态/配置/出征/排行"),
]


def pp(name, desc, typ="int64", fmt="int64"):
    s = {"type": typ}
    if fmt:
        s["format"] = fmt
    return {"name": name, "in": "path", "required": True, "description": desc, "schema": s}


def qp(name, desc, typ="string", required=False, default=None, example=None, enum=None):
    s = {"type": typ}
    if typ == "integer":
        s["format"] = "int64"
    if default is not None:
        s["default"] = default
    if enum:
        s["enum"] = enum
    if example is not None:
        s["example"] = example
    p = {"name": name, "in": "query", "required": required, "description": desc, "schema": s}
    return p


OPS = []


def op(method, path, tag, opid, summary, *, params=(), body=None, data=None, auth=True,
       desc=None, raw=False):
    OPS.append({
        "method": method,
        "path": path,
        "tag": tag,
        "opid": opid,
        "summary": summary,
        "params": list(params),
        "body": body,
        "data": data,
        "auth": auth,
        "desc": desc,
        "raw": raw,
    })


CITY_ID = lambda: pp("id", "城市 id", "integer", "int64")
TILE_ID = lambda: pp("tileId", "地块 id", "integer", "int64")
EXPE_ID = lambda: pp("id", "远征 id", "integer", "int64")
REPORT_ID = lambda: pp("id", "战报 id", "integer", "int64")
OFFICER_ID = lambda: pp("officerId", "军官 id", "integer", "int64")

EMPTY_BODY = O({}, None, "该接口不需要请求体，可传空对象 {} 或省略 body")


# ---------------------------------------------------------------- system
op("get", "/api/health", "system", "healthCheck", "健康检查（直连裸 JSON，不含信封）",
   data="HealthResult", auth=False, raw=True,
   desc="返回服务与数据库状态。注意：此接口**不使用**统一信封，直接把 HealthResult 作为响应体返回。")

# ---------------------------------------------------------------- auth
op("get", "/api/auth/captcha", "auth", "getCaptcha", "获取滑块验证码挑战",
   data="CaptchaChallenge", auth=False,
   desc="一次性挑战，TTL 120 秒；登录/注册时回传 id 与拖动偏移量 captchaOffset（容差 ±4.5）。")
op("get", "/api/auth/public-key", "auth", "getPublicKey", "获取密码加密公钥",
   data="PasswordKeyResponse", auth=False,
   desc="前端用 RSA-OAEP-256 公钥加密明文密码，作为 passwordCipher 传给登录/注册。")
op("post", "/api/auth/login", "auth", "login", "登录并获取 JWT",
   body="LoginRequest", data="LoginResult", auth=False,
   desc="成功返回 token（JWT，默认 72 小时有效）与 playerId。失败：4001 账号或密码错误、1001 滑块校验失败。")
op("post", "/api/auth/register", "auth", "register", "注册账号并创建首城",
   body="RegisterRequest", data="RegisterResult", auth=False,
   desc="注册成功后自动建城并返回 token。失败：3001 账号已存在、3001 无可用出生平原、1001 滑块校验失败。")
op("post", "/api/auth/logout", "auth", "logout", "登出（服务端不吊销 token）",
   data="OkResult", auth=False,
   desc="仅前端清理 token；JWT 无状态，服务端不维护黑名单。")

# ---------------------------------------------------------------- city
op("get", "/api/cities", "city", "listCities", "我的城市列表",
   data=("array", "CitySummary"),
   desc="返回当前玩家的全部城市摘要（调用前会先做惰性结算）。")
op("get", "/api/cities/{id}/detail", "city", "getCityDetail", "城市详情（资源/产量/建筑/可建造）",
   params=[CITY_ID()], data="CityDetail",
   desc="资源、上限、每小时产量与产量明细、人口、仓储比例、建筑列表、市政厅、槽位、可建造列表。失败：4002 城市不属于当前玩家。")
op("post", "/api/cities/{id}/tax", "city", "setCityTax", "设置税率",
   params=[CITY_ID()], body="SetTaxRequest", data="SetTaxResult",
   desc="taxRate 只能是 0/5/10/15/20/25；人口增长百分比随之变化。")
op("post", "/api/cities/{id}/buildings", "city", "buildBuilding", "建造建筑",
   params=[CITY_ID()], body="BuildRequest", data="FinishAtResult",
   desc="消耗资源并占用建造队列。失败：2001 资源不足、3002 槽位已占用、3001 不满足前置条件。")
op("post", "/api/cities/{id}/buildings/{bid}/upgrade", "city", "upgradeBuilding", "升级建筑",
   params=[CITY_ID(), pp("bid", "建筑实例 id", "integer", "int64")],
   body=EMPTY_BODY, data="FinishAtResult",
   desc="路径参数已含全部信息，body 可为空对象。")
op("post", "/api/cities/{id}/buildings/{bid}/downgrade", "city", "downgradeBuilding", "降级或拆除建筑",
   params=[CITY_ID(), pp("bid", "建筑实例 id", "integer", "int64")],
   body=EMPTY_BODY, data="DowngradeResult",
   desc="0 级时拆除并释放槽位。")
op("post", "/api/cities/{id}/buildings/{bid}/workers", "city", "setBuildingWorkers", "分配建筑工人",
   params=[CITY_ID(), pp("bid", "建筑实例 id", "integer", "int64")],
   body="WorkersRequest", data=None,
   desc="当前版本该接口恒返回 3001 状态冲突（与 Java 基线一致：人口由税率与自动分配控制）。")
op("post", "/api/cities/{id}/townhall/upgrade", "city", "upgradeTownhall", "升级市政厅",
   params=[CITY_ID()], body=EMPTY_BODY, data="FinishAtResult",
   desc="市政厅升级会同时提升地块槽位与建造队列上限。")
op("post", "/api/cities/{id}/storage-ratio", "city", "setStorageRatio", "设置资源入库比例",
   params=[CITY_ID()], body="StorageRatioRequest", data="StorageRatioResult",
   desc="四项之和必须为 100，否则 1001 参数错误。")

# ---------------------------------------------------------------- production
op("get", "/api/cities/{id}/production", "production", "getProductionView", "生产（征兵）面板",
   params=[CITY_ID()], data="ProductionView",
   desc="兵工厂队列、兵种定义与解锁状态、现有兵力、闲置人口、兵力上限、资源。无兵工厂返回 1001。")
op("post", "/api/cities/{id}/production", "production", "createProduction", "征兵下单",
   params=[CITY_ID()], body="ProductionCreateRequest", data=None,
   desc="成功后 data 为 null，需重新拉取生产面板。失败：1001 缺少兵种、1002 数量非法、2001 资源不足、2002 人口不足、2003 产能/装载量不足、2004 产能已满。")
op("post", "/api/cities/{id}/production/rapid", "production", "rapidProduction", "快速征兵（金币加速）",
   params=[CITY_ID()], body="ProductionRapidRequest", data="RapidResult",
   desc="按空闲兵工厂槽位并行下单，返回并行订单数与每槽数量。")
op("post", "/api/cities/{id}/production/reallocate", "production", "reallocateProduction", "重新调配生产订单",
   params=[CITY_ID()], body=EMPTY_BODY, data="ReallocateResult",
   desc="把排队订单重新分配到已达标的兵工厂。")
op("post", "/api/cities/{id}/production/disband", "production", "disbandTroops", "解散部队（返还人口）",
   params=[CITY_ID()], body="DisbandRequest", data="DisbandResult",
   desc="失败：1001 兵种不存在、2001 兵力不足。")
op("post", "/api/production/orders/{id}/cancel", "production", "cancelProductionOrder", "取消生产订单",
   params=[pp("id", "订单 id", "integer", "int64")], body=EMPTY_BODY, data=None,
   desc="返还已投入资源。失败：3001 订单不存在或已完成。")

# ---------------------------------------------------------------- map
op("get", "/api/map/tiles", "map", "listMapTiles", "查询地图地块",
   params=[
       qp("minX", "左上角 X，缺省 0", "integer", default=0),
       qp("minY", "左上角 Y，缺省 0", "integer", default=0),
       qp("maxX", "右下角 X，缺省 99", "integer", default=99),
       qp("maxY", "右下角 Y，缺省 99", "integer", default=99),
   ], data=("array", "MapTile"),
   desc="四个坐标都会被 clamp 到 0..99。返回地块归属、守军科技与宝石候选。")
op("get", "/api/map/cities", "map", "listMapCities", "查询地图上的城市标记",
   data=("array", "MapCity"),
   desc="用于世界地图渲染城市点位与战力。")

# ---------------------------------------------------------------- wildland
op("get", "/api/wildlands", "wildland", "listWildlands", "我的野地总览",
   data="WildlandView",
   desc="按城市分组统计，并返回每块野地的驻军、采集与宝石候选状态。")
op("post", "/api/wildlands/{tileId}/abandon", "wildland", "abandonWildland", "放弃野地",
   params=[TILE_ID()], body=EMPTY_BODY, data="AbandonResult",
   desc="释放地块归属；有驻军时需先撤回。失败：3001/3004 状态不满足。")
op("post", "/api/wildlands/{tileId}/collect/start", "wildland", "startWildlandCollect", "开始采集野地",
   params=[TILE_ID()], body="CollectStartRequest", data="CollectStartResult",
   desc="未指定 expeditionId/officerId 时自动选择驻守远征与军官。失败：3001 无驻军、3002 已占用。")
op("post", "/api/wildlands/{tileId}/collect/stop", "wildland", "stopWildlandCollect", "停止采集并结算",
   params=[TILE_ID()], body="CollectStartRequest", data="CollectStopResult",
   desc="结算已采资源，并按小时折算的宝石摇奖结果（含保底）。")
op("post", "/api/wildlands/{tileId}/found-city", "wildland", "foundCity", "在野地上建城",
   params=[TILE_ID()], body="FoundCityRequest", data="FoundCityResult",
   desc="需要有建城资格（官职城市槽位未满）。失败：2001 资源不足、3001 无建城资格、3004 地块状态不满足。")

# ---------------------------------------------------------------- expedition
op("post", "/api/expeditions/preview", "expedition", "previewExpedition", "远征预演（消耗/耗时/到达时间）",
   body="ExpeditionPreviewRequest", data="ExpeditionPreview",
   desc="不落库，只计算石油消耗、行军时长与到达时间。")
op("post", "/api/expeditions", "expedition", "createExpedition", "创建远征",
   body="ExpeditionCreateRequest", data="ExpeditionCreateResult",
   desc="idempotentKey 用于幂等：重复提交返回同一远征（duplicate=true）。失败：2001/2002/2003、3001 槽位已满。")
op("get", "/api/expeditions/active", "expedition", "listActiveExpeditions", "远征营地（进行中的远征）",
   params=[qp("cityId", "城市 id，缺省 0 表示全部", "integer", default=0, example=5)],
   data="ExpeditionActive")
op("post", "/api/expeditions/{id}/retreat", "expedition", "retreatExpedition", "撤退远征",
   params=[EXPE_ID()], body=EMPTY_BODY, data=None,
   desc="成功后 data 为 null。失败：3001 状态不允许撤退（如已交战或已返回）。")

# ---------------------------------------------------------------- report
op("get", "/api/reports", "report", "listReports", "战报列表",
   params=[
       qp("cityId", "城市 id（必填）", "integer", required=True, example=5),
       qp("limit", "条数，缺省 50，范围 1..100", "integer", default=50),
   ], data=("array", "ReportItem"),
   desc="按时间倒序。缺少 cityId 返回 1001。")
op("get", "/api/reports/{id}/live", "report", "getLiveBattle", "实时战斗视图",
   params=[REPORT_ID()], data="LiveBattleView",
   desc="战斗未开始时 status=QUEUED，进行中为 BATTLE，结束后为 FINISHED。")
op("post", "/api/reports/{id}/command", "report", "sendBattleCommand", "提交战斗指令",
   params=[REPORT_ID()], body="ReportCommandRequest", data="ReportCommandResult",
   desc="仅准备阶段/每轮之间可提交；战斗不存在或已结束时返回 {ok:false, reason}。")

# ---------------------------------------------------------------- tech
op("get", "/api/cities/{id}/tech", "tech", "getTechView", "科技面板",
   params=[CITY_ID()], data="TechView",
   desc="研究所等级、研究槽位、进行中项目、全部科技（含下一级成本与可研究原因）。")
op("post", "/api/cities/{id}/tech/{techId}/start", "tech", "startTech", "开始研究",
   params=[CITY_ID(), pp("techId", "科技配置 id", "integer", "int64")],
   body=EMPTY_BODY, data=None,
   desc="失败：2001 资源不足、3002 研究槽位已占用、3001 等级已满或前置未满足。")
op("post", "/api/tech/projects/{id}/cancel", "tech", "cancelTechProject", "取消研究",
   params=[pp("id", "研究项目 id", "integer", "int64")], body=EMPTY_BODY, data=None,
   desc="返还 80% 金币与 40% 资源，槽位立即释放。")

# ---------------------------------------------------------------- defense
op("get", "/api/defense", "defense", "getDefenseView", "防御面板",
   params=[qp("cityId", "城市 id（必填）", "integer", required=True, example=5)],
   data="DefenseView",
   desc="城墙等级、防御空间、已建武器与在建订单、可用资源。")
op("post", "/api/defense/build", "defense", "buildDefense", "建造防御武器",
   body="DefenseBuildRequest", data=None,
   desc="失败：2001 资源不足、2003 装载量（防御空间）不足、3002 订单槽位已占用。")
op("post", "/api/defense/orders/{id}/cancel", "defense", "cancelDefenseOrder", "取消防御建造订单",
   params=[pp("id", "订单 id", "integer", "int64")], body=EMPTY_BODY, data=None,
   desc="全额返还石头/石油/稀有。")

# ---------------------------------------------------------------- formation
op("get", "/api/formations", "formation", "getFormations", "阵型面板",
   data="FormationView",
   desc="已学阵型、全部阵型、主动槽位、卷轴/书数量。")
op("post", "/api/formations/learn", "formation", "learnFormation", "随机学习阵型",
   body=EMPTY_BODY, data="FormationResult",
   desc="消耗阵型卷轴，随机学会一个未学阵型；槽位满时需用 learn-specific 指定替换。")
op("post", "/api/formations/learn-specific", "formation", "learnFormationSpecific", "学习指定阵型",
   body="FormationSpecificRequest", data="FormationResult",
   desc="槽位已满时必须提供 replaceId。失败：2001 缺少道具、3002 槽位已占用、3001 已学会。")
op("post", "/api/formations/upgrade", "formation", "upgradeFormation", "升级阵型",
   body="FormationUpgradeRequest", data="FormationResult",
   desc="消耗阵型书提升阵型等级。")

# ---------------------------------------------------------------- officer
op("get", "/api/cities/{id}/officers/academy", "officer", "getOfficerAcademy", "军官学院",
   params=[CITY_ID()], data="AcademyView",
   desc="学院等级、容量、免费刷新次数、金币与候选军官列表。")
op("post", "/api/cities/{id}/officers/refresh", "officer", "refreshOfficerCandidates", "刷新军官候选",
   params=[CITY_ID()], body=EMPTY_BODY, data="AcademyView",
   desc="优先消耗免费次数，用尽后消耗金币。")
op("post", "/api/cities/{id}/officers/{officerId}/recruit", "officer", "recruitOfficer", "招募军官",
   params=[CITY_ID(), OFFICER_ID()], body=EMPTY_BODY, data=None,
   desc="成功 data=null。失败：2001 金币不足、3002 幕府满员。")
op("get", "/api/cities/{id}/officers/staff", "officer", "getOfficerStaff", "幕府（在职军官）",
   params=[CITY_ID()], data="StaffView",
   desc="幕府等级、容量、已用、市长 id 与军官列表。")
op("get", "/api/cities/{id}/officers/transfer-options", "officer", "getOfficerTransferOptions", "军官调动面板（含可调往城市）",
   params=[CITY_ID()], data="OfficerTransferView",
   desc="返回本城军官与其它城市的空位信息。")
op("post", "/api/officers/{officerId}/transfer", "officer", "transferOfficer", "把军官调到其它城市",
   params=[OFFICER_ID()], body="OfficerTransferRequest", data="OfficerTransferView",
   desc="失败：4002 目标城市不属于自己、3002 目标幕府满员、3001 军官忙碌中。")
op("post", "/api/cities/{id}/officers/{officerId}/mayor", "officer", "appointMayor", "任命市长",
   params=[CITY_ID(), OFFICER_ID()], body=EMPTY_BODY, data="StaffView",
   desc="返回任命后的幕府视图。失败：3001 军官不在该城/忙碌中。")
op("delete", "/api/cities/{id}/officers/mayor", "officer", "removeMayor", "撤免市长",
   params=[CITY_ID()], data=None,
   desc="成功后 data 为 null。")
op("post", "/api/officers/{officerId}/nickname", "officer", "setOfficerNickname", "设置军官昵称",
   params=[OFFICER_ID()], body="OfficerNicknameRequest", data=None,
   desc="nickname 为空/null 表示清除。失败：1001 昵称过长。")
op("post", "/api/officers/{officerId}/use-item", "officer", "useOfficerItem", "对军官使用道具（属性书/技能书）",
   params=[OFFICER_ID()], body="OfficerUseItemRequest", data="Officer",
   desc="返回更新后的军官对象。失败：2001 道具不足、3001 已达属性上限。")
op("post", "/api/officers/{officerId}/swap-skill", "officer", "swapOfficerSkill", "更换军官技能",
   params=[OFFICER_ID()], body=EMPTY_BODY, data="SwapSkillResult",
   desc="消耗技能重置道具，返回 removed / gained。")
op("post", "/api/officers/{officerId}/dismiss", "officer", "dismissOfficer", "遣散军官",
   params=[OFFICER_ID()], body=EMPTY_BODY, data=None,
   desc="成功后 data 为 null。失败：3001 军官忙碌中或是市长。")

# ---------------------------------------------------------------- item
op("get", "/api/items", "item", "listItems", "我的背包",
   data=("array", "ItemSlot"),
   desc="返回全部持有道具（类别/名称/图标/描述/数量）。")
op("get", "/api/items/queues", "item", "listItemQueues", "可加速队列（建筑/研究/生产）",
   params=[qp("cityId", "城市 id，缺省 0", "integer", default=0, example=5)],
   data=("array", "ItemQueue"),
   desc="用于道具「加速」目标选择。")
op("post", "/api/items/use", "item", "useItem", "使用道具",
   body="ItemUseRequest", data="ItemUseResult",
   desc="不同道具读取不同附加字段（count/x/y/raceId/targetType/targetId/jewelType）。失败：2001 道具不足、3001 使用条件不满足、2002 人口已满。")

# ---------------------------------------------------------------- jewel
op("get", "/api/jewels", "jewel", "listJewels", "我的宝石",
   data=("array", "Jewel"),
   desc="全部宝石类型与持有数量。")
op("get", "/api/jewels/collect-logs", "jewel", "listJewelCollectLogs", "采集摇奖记录",
   params=[qp("limit", "条数，缺省 20，范围 1..50", "integer", default=20)],
   data=("array", "JewelCollectLog"),
   desc="按时间倒序返回野地采集的宝石摇奖明细。")

# ---------------------------------------------------------------- hospital
op("get", "/api/cities/{id}/hospital", "hospital", "getHospitalView", "医院（伤员）面板",
   params=[CITY_ID()], data="HospitalView",
   desc="医院等级、治疗费率、可治疗时间窗、伤员列表与总费用。")
op("post", "/api/cities/{id}/hospital/heal", "hospital", "healAllWounded", "一键治疗全部伤员",
   params=[CITY_ID()], body=EMPTY_BODY,
   data=("inline", O({
       "message": S("提示", "已治疗 60 名伤员"),
       "healed": L("治疗数量", 60),
       "totalGold": L("消耗金币", 480),
       "gold": L("治疗后金币", 1080),
   }, ["message"])),
   desc="消耗金币恢复伤员。失败：2001 金币不足、3001 无伤员。")

# ---------------------------------------------------------------- trade
op("get", "/api/cities/{id}/trade", "trade", "getTradeView", "贸易面板",
   params=[CITY_ID()], data="TradeView",
   desc="贸易所等级、槽位、资源/宝石买卖价、进行中订单与服务器时间。")
op("post", "/api/cities/{id}/trade/orders", "trade", "createTradeOrder", "下单交易",
   params=[CITY_ID()], body="TradeCreateRequest", data="TradeCreateResult",
   desc="side=BUY/SELL 时需 resource；side=JEWEL_SELL 时需 jewelType。失败：1001 参数、1002 数量、2001 金币/资源不足、3002 订单槽位已占用。")
op("post", "/api/trade/orders/{id}/cancel", "trade", "cancelTradeOrder", "取消交易订单",
   params=[pp("id", "订单 id", "integer", "int64")], body=EMPTY_BODY,
   data=("inline", O({"refunded": L("退款金币", 10000), "message": S(None, "订单已取消")}, ["message"])),
   desc="仅 QUEUED 状态可取消，配送中不可取消（3001）。")

# ---------------------------------------------------------------- signin
op("get", "/api/signin", "signin", "getSigninStatus", "签到面板",
   data="SigninStatus",
   desc="今日日期、是否已签、周期进度、累计天数、每日与里程碑奖励规则。")
op("post", "/api/signin", "signin", "signIn", "签到并领取奖励",
   data="SigninResult",
   desc="同一自然日只能签一次；返回值在面板基础上额外带 rewards。失败：3003 重复签到。")

# ---------------------------------------------------------------- rank
op("get", "/api/rank", "rank", "getRank", "官职面板",
   data="RankView",
   desc="当前品级、可占城市数、晋升成本与全部品级表。")
op("post", "/api/rank/promote", "rank", "promoteRank", "晋升官职",
   body=EMPTY_BODY, data="RankView",
   desc="扣除当前品级所需宝石并升一品，返回晋升后的面板。失败：2001 宝石不足、3001 已达最高品级。")

# ---------------------------------------------------------------- race
op("get", "/api/race", "race", "getRace", "种族面板",
   data="RaceView",
   desc="全部种族、已选种族、是否可免费选择、换族令道具 id、解锁所需市政厅等级。")
op("post", "/api/race/choose", "race", "chooseRace", "选择种族（首次免费，仅一次）",
   body="RaceChooseRequest", data="RaceView",
   desc="错过首次机会后只能用换族令（道具接口）。失败：3001 已选择过、3001 市政厅等级不足。")

# ---------------------------------------------------------------- leaderboard
op("get", "/api/leaderboard/power", "leaderboard", "getPowerLeaderboard", "战力排行榜",
   params=[
       qp("page", "页码，缺省 1", "integer", default=1),
       qp("size", "每页条数，缺省 30", "integer", default=30),
   ], data="LeaderboardPage",
   desc="含战力分解与我的名次。")
op("get", "/api/leaderboard/official", "leaderboard", "getOfficialLeaderboard", "官职排行榜",
   params=[
       qp("page", "页码，缺省 1", "integer", default=1),
       qp("size", "每页条数，缺省 30", "integer", default=30),
   ], data="LeaderboardPage",
   desc="按官职品级再按战力排序。")
op("get", "/api/leaderboard/me", "leaderboard", "getMyPower", "我的实时战力与名次",
   data=("inline", O({
       "rank": I("战力榜名次（0 表示未上榜）", 37),
       "power": L("总战力", 128000),
       "live": ref("LivePower"),
   }, ["rank", "power", "live"], "我的战力")),
   desc="实时计算，不受快照影响。")

# ---------------------------------------------------------------- announcement
op("get", "/api/announcements", "announcement", "listAnnouncements", "公告列表",
   data="AnnouncementList",
   desc="包含已读/已领/过期/可领状态与附件。")
op("get", "/api/announcements/unread", "announcement", "getUnreadAnnouncements", "未读公告数",
   data="UnreadResult")
op("post", "/api/announcements/{id}/read", "announcement", "readAnnouncement", "标记公告已读",
   params=[pp("id", "玩家公告记录 id", "integer", "int64")], body=EMPTY_BODY, data="OkResult",
   desc="失败：1004 公告不存在。")
op("post", "/api/announcements/{id}/claim", "announcement", "claimAnnouncement", "领取公告奖励",
   params=[pp("id", "玩家公告记录 id", "integer", "int64")], body=EMPTY_BODY,
   data="AnnouncementClaimResult",
   desc="失败：3001 已领取或已过期、3003 重复领取。")

# ---------------------------------------------------------------- phantom
op("get", "/api/phantom/status", "phantom", "getPhantomStatus", "幻影状态（次数/伤害/名次）",
   data="PhantomStatus")
op("get", "/api/phantom/config", "phantom", "getPhantomConfig", "幻影配置（前端展示用）",
   data="PhantomConfig")
op("post", "/api/phantom/start", "phantom", "startPhantom", "发起幻影出征",
   body="PhantomStartRequest", data="PhantomStartResult",
   desc="失败：2001/2002、3001 次数用尽、3002 进行中战斗已满。")
op("get", "/api/phantom/rank", "phantom", "getPhantomRank", "幻影排行榜",
   params=[
       qp("day", "游戏日 yyyy-MM-dd，缺省今天", example="2026-12-10"),
       qp("page", "页码，缺省 1", "integer", default=1),
       qp("size", "每页条数，缺省 30", "integer", default=30),
   ], data="PhantomRankPage")


# --------------------------------------------------------------------------
# 组装
# --------------------------------------------------------------------------
def sample(schema, name_hint=None, depth=0):
    """从 schema 造一个尽量真实的示例。"""
    if depth > 5:
        return None
    if not isinstance(schema, dict):
        return None
    if "$ref" in schema:
        nm = schema["$ref"].rsplit("/", 1)[-1]
        return sample(SCHEMAS.get(nm, {}), nm, depth + 1)
    if "allOf" in schema:
        return sample(schema["allOf"][0], name_hint, depth + 1)
    if "example" in schema and schema["example"] is not None:
        return schema["example"]
    t = schema.get("type")
    if t == "object":
        props = schema.get("properties") or {}
        if not props:
            return {} if not schema.get("nullable") else None
        out = {}
        for k, v in props.items():
            if isinstance(v, dict) and v.get("nullable") and "example" in v and v["example"] is None:
                out[k] = None
            else:
                out[k] = sample(v, k, depth + 1)
        return out
    if t == "array":
        return [sample(schema.get("items", {}), name_hint, depth + 1)]
    if t in ("integer", "number"):
        return 0
    if t == "string":
        en = schema.get("enum")
        return en[0] if en else ""
    if t == "boolean":
        return False
    return None


def data_schema(data):
    if data is None:
        return {"type": "object", "nullable": True, "description": "成功时 data 为 null"}
    if isinstance(data, tuple):
        kind, payload = data
        if kind == "array":
            return A(ref(payload))
        if kind == "inline":
            return payload
        raise ValueError(kind)
    return ref(data)


def envelope_props(data):
    return {
        "code": I("0 表示成功", 0),
        "message": S("成功为 \"ok\"", "ok"),
        "data": data_schema(data),
        "serverTime": {"type": "integer", "format": "int64", "example": SERVER_TIME},
        "configVersion": {"type": "string", "example": CONFIG_VERSION},
    }


def build():
    paths = {}
    seen = set()
    ops_by_tag = {}

    for o in OPS:
        key = (o["method"], o["path"])
        if key in seen:
            raise SystemExit("重复路由: %s %s" % key)
        seen.add(key)
        ops_by_tag[o["tag"]] = ops_by_tag.get(o["tag"], 0) + 1

        ds = data_schema(o["data"])
        if o["raw"]:
            resp200 = {
                "description": "成功",
                "content": {"application/json": {"schema": ds, "example": sample(ds)}},
            }
        else:
            body_props = envelope_props(o["data"])
            example = {
                "code": 0,
                "message": "ok",
                "data": sample(ds),
                "serverTime": SERVER_TIME,
                "configVersion": CONFIG_VERSION,
            }
            resp200 = {
                "description": "成功（HTTP 200 + code=0）",
                "content": {
                    "application/json": {
                        "schema": {
                            "type": "object",
                            "required": ["code", "message", "data", "serverTime", "configVersion"],
                            "properties": body_props,
                        },
                        "example": example,
                    }
                },
            }

        params = list(o["params"])
        operation = {
            "tags": [o["tag"]],
            "summary": o["summary"],
            "operationId": o["opid"],
            "parameters": params,
            "responses": {
                "200": resp200,
                "404": {
                    "description": "路由不存在（唯一会返回非 200 的情况）",
                    "content": {
                        "application/json": {
                            "schema": ref("ErrorEnvelope"),
                            "example": {
                                "code": 1004,
                                "message": "接口不存在：%s（请确认后端已部署最新版本）" % o["path"],
                                "data": None,
                                "serverTime": SERVER_TIME,
                                "configVersion": CONFIG_VERSION,
                            },
                        }
                    },
                },
            },
            "security": BEARER if o["auth"] else PUBLIC,
        }
        if o["desc"]:
            operation["description"] = o["desc"]

        if o["body"] is not None:
            b = o["body"]
            if isinstance(b, str):
                bschema = ref(b)
            elif isinstance(b, tuple):
                bschema = A(ref(b[1]))
            else:
                bschema = b
            operation["requestBody"] = {
                "required": True,
                "content": {"application/json": {"schema": bschema, "example": sample(bschema)}},
            }

        paths.setdefault(o["path"], {})[o["method"]] = operation

    # 路径级公共参数保持为空（全部写在 operation 上，避免与操作级冲突）

    doc = {
        "openapi": "3.0.3",
        "info": {
            "title": "AG 后端 API",
            "version": CONFIG_VERSION,
            "description": (
                "AG（Ancient Generals）后端 HTTP 接口。\n\n"
                "- 统一响应信封：`{code, message, data, serverTime, configVersion}`；`code=0` 表示成功。\n"
                "- 业务错误一律 **HTTP 200 + 非 0 code**；只有未匹配的路由返回 **HTTP 404 + code 1004**。\n"
                "- 鉴权：`Authorization: Bearer <JWT>`，JWT 由 `/api/auth/login`、`/api/auth/register` 返回。"
                " `/api/auth/**`、`/api/health` 免鉴权。\n"
                "- 时间字段除特别标注外均为 **epoch 毫秒**；`nextDecayAt`、签到日期为字符串。\n"
                "- `GET /api/health` 直接返回健康对象，**不包信封**。\n\n"
                "错误码：1001 参数错误、1002 数量不符合规则、1004 接口不存在、2001 资源不足、2002 人口不足、"
                "2003 装载量不足、2004 产能已满、3001 状态冲突、3002 卡槽/槽位已占用、3003 重复操作、"
                "3004 地块状态不满足、4001 未登录、4002 无权限、4003 操作频繁、5001 系统错误、5002 结算失败。"
            ),
        },
        "servers": [{"url": "/", "description": "同源部署（前端 dev 代理指向 Rust 服务）"}],
        "tags": [{"name": t, "description": d} for t, _, d in TAGS],
        "security": BEARER,
        "paths": paths,
        "components": {
            "securitySchemes": {
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "bearerFormat": "JWT",
                    "description": "把登录得到的 token 放在 `Authorization: Bearer <token>` 头里",
                }
            },
            "schemas": SCHEMAS,
        },
    }
    return doc, ops_by_tag


def main():
    check_only = "--check" in sys.argv
    doc, ops_by_tag = build()

    # 自检：JSON 可序列化 + 所有 $ref 都能解析 + tag 都在顶层声明
    decl = {t for t, _, _ in TAGS}
    for o in OPS:
        if o["tag"] not in decl:
            raise SystemExit("未声明的 tag: " + o["tag"])

    def walk(node):
        if isinstance(node, dict):
            r = node.get("$ref")
            if isinstance(r, str) and r.startswith("#/components/schemas/"):
                if r.rsplit("/", 1)[-1] not in SCHEMAS:
                    raise SystemExit("悬空的 $ref: " + r)
            for v in node.values():
                walk(v)
        elif isinstance(node, list):
            for v in node:
                walk(v)

    walk(doc)

    if check_only:
        print("check ok: %d operations" % len(OPS))
        return

    out = os.path.join(ROOT, "assets", "openapi.json")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    text = json.dumps(doc, ensure_ascii=False, indent=2) + "\n"
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)

    data = json.loads(open(out, encoding="utf-8").read())
    print("written:", out)
    print("bytes:", len(text.encode("utf-8")))
    print("operations:", len(OPS), "paths:", len(doc["paths"]))
    print("schemas:", len(SCHEMAS))
    for t, cn, _ in TAGS:
        print("  %-14s %s %2d" % (t, cn, ops_by_tag.get(t, 0)))
    assert data["openapi"] == "3.0.3"


if __name__ == "__main__":
    main()
