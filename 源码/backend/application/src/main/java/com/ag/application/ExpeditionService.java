package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.domain.battle.BattleSnapshot;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ExpeditionMapper;
import com.ag.infra.mapper.FormationMapper;
import com.ag.infra.mapper.OfficerMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.PhantomMapper;
import com.ag.infra.mapper.TileMapper;
import com.ag.infra.redis.RedisKeys;
import com.ag.infra.redis.SettleQueue;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.Instant;
import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 出征用例（US-7-2）：
 * 校验兵量与负重（装载量-石油≥0，01 §11.4）→ 扣资源扣兵 → 插入 expedition（幂等键唯一兜底）
 * → ZSet 注册到点（事务提交后）。
 * 快照冻结（24 §5.3）：出发时刻编成整体 JSONB，途中改配置不影响已出发部队。
 */
@Service
public class ExpeditionService {

    public static final int TYPE_RECON = 1;
    public static final int TYPE_RAID = 2;
    public static final int TYPE_CONQUER = 3;
    public static final int TYPE_DISPATCH = 4;
    public static final int TYPE_TRANSPORT = 5;
    public static final int TYPE_COLLECT = 6;
    /** 城市 → 己方城市部队调动：抵达后部队并入目标城市，不返程。 */
    public static final int TYPE_TRANSFER = 7;
    /** 城市 → 己方城市资源运输：系统运输队，不消耗部队，资源抵达后直接入库。 */
    public static final int TYPE_CITY_SUPPLY = 8;

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final CityMapper cityMapper;
    private final ExpeditionMapper expeditionMapper;
    private final TileMapper tileMapper;
    private final OfficerMapper officerMapper;
    private final BuildingMapper buildingMapper;
    private final TechEffectService techEffectService;
    private final FormationMapper formationMapper;
    private final ProductionMapper productionMapper;
    private final SettleQueue settleQueue;
    private final WildlandService wildlandService;
    private final PhantomMapper phantomMapper;
    private final RaceBonusService raceBonusService;

    /** 指挥部出征支数上限（第六章：L1 1支 → L10 8支，L1→L2/L3→L4 持平） */
    private static final int[] HQ_SLOTS = {1, 1, 2, 2, 3, 4, 5, 6, 7, 8};
    /** 指挥部每支兵数上限（第六章表） */
    private static final long[] HQ_UNIT_CAP = {2500, 4500, 7500, 12000, 18000, 25000, 35000, 55000, 80000, 120000};

    /**
     * 行军偏移量（11.1 全局速度缩放系数）。
     * 基准：速度 3 的步兵走 1 格 = 1/3 × 1/24 小时 = 50 秒。
     * 速度 8 的卡车走 1 格 ≈ 18.75 秒；跨 10 格按调和平均速度线性放大。
     */
    private static final double MARCH_OFFSET = 1.0 / 24;

    public ExpeditionService(CityMapper cityMapper, ExpeditionMapper expeditionMapper,
                             TileMapper tileMapper, OfficerMapper officerMapper,
                             BuildingMapper buildingMapper, TechEffectService techEffectService,
                             FormationMapper formationMapper, ProductionMapper productionMapper,
                             SettleQueue settleQueue, WildlandService wildlandService,
                             PhantomMapper phantomMapper, RaceBonusService raceBonusService) {
        this.cityMapper = cityMapper;
        this.expeditionMapper = expeditionMapper;
        this.tileMapper = tileMapper;
        this.officerMapper = officerMapper;
        this.buildingMapper = buildingMapper;
        this.techEffectService = techEffectService;
        this.formationMapper = formationMapper;
        this.productionMapper = productionMapper;
        this.settleQueue = settleQueue;
        this.wildlandService = wildlandService;
        this.phantomMapper = phantomMapper;
        this.raceBonusService = raceBonusService;
    }

    /** 行军测算（11.1/11.4）：欧氏距离 D、兵数加权调和平均速度 V、T = D/V×偏移量、往返油耗 */
    /** 目的地是否为己方城市/已占领野地（用于 10.5.4 驻地间时间减半）。 */
    private boolean isOwnTarget(CityMapper.City city, TileMapper.Tile to) {
        if (to == null) return false;
        if (to.status == 3 && to.ownerCityId != null) {
            CityMapper.City owner = cityMapper.findById(to.ownerCityId);
            return owner != null && owner.playerId == city.playerId;
        }
        if (to.status == 2) {
            if (to.id == city.tileId) return true;
            return cityMapper.findByPlayerId(city.playerId).stream()
                    .anyMatch(c -> c.tileId == to.id);
        }
        return false;
    }

    private Map<String, Object> marchCalc(CityMapper.City city, long toTileId, Map<Integer, Long> units) {
        return marchCalc(city, toTileId, units, null, false);
    }

    /**
     * @param slowest true 用于运输/派遣：速度取编队最慢单位，并计入带队军官后勤 ×(1+后勤×0.3%)；
     *                false 用于战斗出征：兵数加权调和平均，不代入军官。
     */
    private Map<String, Object> marchCalc(CityMapper.City city, long toTileId, Map<Integer, Long> units,
                                          Long officerId, boolean slowest) {
        TileMapper.Tile from = tileMapper.findById(city.tileId);
        TileMapper.Tile to = tileMapper.findById(toTileId);
        if (from == null || to == null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "目标地块不存在");
        }
        double distance = Math.sqrt(Math.pow(to.x - from.x, 2) + Math.pow(to.y - from.y, 2));

        long total = 0;
        double sum = 0;    // Σ(兵数/速度)
        double slow = Double.MAX_VALUE;
        long load = 0;
        double oilPerGrid = 0;
        for (Map.Entry<Integer, Long> e : units.entrySet()) {
            GameConfigHolder.TroopDef def = GameConfigHolder.troop(e.getKey());
            long c = e.getValue();
            total += c;
            sum += c / (double) Math.max(1, def.speed);
            slow = Math.min(slow, Math.max(1, def.speed));
            load += def.load * c;
            oilPerGrid += def.oilPerKm * c;
        }
        if (total <= 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "编队为空");
        }
        double speed;
        if (slowest) {
            speed = slow;
            if (officerId != null) {
                OfficerMapper.Officer o = officerMapper.findById(officerId);
                if (o != null) speed *= (1 + o.logi * 0.003);
            }
        } else {
            speed = total / sum; // 兵数加权调和平均（慢兵拖慢全队）
        }
        // 10.6.4 高速推进：行军/调拨速度 +10%/级；战斗内部另由快照应用
        speed *= 1 + 0.10 * Math.max(0, Math.min(10, techEffectService.effectiveLevel(city, 9)));
        // 10.6.5 野战携行：外出负重上限 +10%/级
        load = Math.round(load * (1 + 0.10 * Math.max(0, Math.min(10,
                techEffectService.effectiveLevel(city, 11)))));
        // 10.5.4：起点（城市）和终点均为己方控制时，地图移动时间 ×0.5（驻地间系数）。
        boolean residentHalf = isOwnTarget(city, to);
        double hours = distance / speed * MARCH_OFFSET * (residentHalf ? 0.5 : 1.0);
        long marchSec = Math.max(1, (long) Math.ceil(hours * 3600));
        // ×2 = 往返；目的地为己方时减半；朝蟒种族出征油耗 -10%
        long oilCost = (long) Math.floor(oilPerGrid * distance * 2 * (residentHalf ? 0.5 : 1.0)
                * raceBonusService.marchOilMult(city.playerId));
        Map<String, Object> m = new HashMap<>();
        m.put("distance", Math.round(distance * 10) / 10.0);
        m.put("speed", Math.round(speed * 100) / 100.0);
        m.put("marchSec", marchSec);
        m.put("residentHalf", residentHalf);
        m.put("oilCost", oilCost);
        m.put("load", load);
        m.put("carry", load - oilCost); // 可用装载量 C = 总负重 − 石油消耗（负数表示负重不足）
        m.put("cityOil", city.oil);
        m.put("raceName", raceBonusService.of(city.playerId) == null ? "" : raceBonusService.of(city.playerId).name);
        m.put("raceOilMult", raceBonusService.marchOilMult(city.playerId));
        m.put("raceUnitCapMult", raceBonusService.marchUnitCapMult(city.playerId));
        return m;
    }

    /** 出征预览：实时算行军时间/油耗/负重，不下单不扣资源（前端标红不足项） */
    public Map<String, Object> preview(long playerId, long cityId, long toTileId, Map<Integer, Long> units) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return marchCalc(city, toTileId, units);
    }

    @Transactional
    public Map<String, Object> create(long playerId, long cityId, int type, long toTileId,
                                      Map<Integer, Long> units, Long officerId, Integer formationId, String idemKey,
                                      Map<String, Long> cargo) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        if (idemKey == null || idemKey.isBlank()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "缺少幂等键");
        }
        // 幂等预检（TC-API-002）：重复提交直接返回首次结果，不再走资源校验
        if (expeditionMapper.findByIdemKey(idemKey) != null) {
            Map<String, Object> dup = new HashMap<>();
            dup.put("duplicate", true);
            return dup;
        }

        // 城市间调动/资源运输：目的地必须是玩家自己的另一座城市。
        boolean cityTransfer = type == TYPE_TRANSFER;
        boolean citySupply = type == TYPE_CITY_SUPPLY;
        if (cityTransfer || citySupply) {
            if (toTileId == city.tileId) {
                throw new BizException(ErrorCode.PARAM_INVALID,
                        citySupply ? "不能把资源运往出发城市本身" : "不能把部队调往出发城市本身");
            }
            CityMapper.City dest = cityMapper.findByTileId(toTileId);
            if (dest == null || dest.playerId != playerId) {
                throw new BizException(ErrorCode.PARAM_INVALID,
                        citySupply ? "目的地不是你的城市，无法运输资源" : "目的地不是你的城市，无法调动部队");
            }
        }

        // 非战斗任务（派遣/运输/采集）：目标必须是己方已占领野地；运输/采集要求目的地已有驻军。
        boolean nonCombat = type == TYPE_DISPATCH || type == TYPE_TRANSPORT || type == TYPE_COLLECT;
        Map<String, Long> moveCargo = new LinkedHashMap<>();
        if (nonCombat) {
            TileMapper.Tile target = tileMapper.findById(toTileId);
            if (target == null || target.status != 3 || target.ownerCityId == null
                    || target.ownerCityId.longValue() != cityId) {
                throw new BizException(ErrorCode.PARAM_INVALID, "只能对己方已占领的野地执行派遣/运输/采集");
            }
            if ((type == TYPE_TRANSPORT || type == TYPE_COLLECT) && garrisonsAt(cityId, toTileId).isEmpty()) {
                throw new BizException(ErrorCode.PARAM_INVALID,
                        "目的地还没有驻军：请先派一支「派遣」部队过去，再运输/采集");
            }
            if (type == TYPE_TRANSPORT || type == TYPE_DISPATCH) {
                // 派遣可空手出发，也可顺手带资源到新驻军；运输必须至少带一种资源。
                moveCargo = normalizeCargo(cargo);
                if (type == TYPE_TRANSPORT && moveCargo.isEmpty()) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "请选择要运输的资源");
                }
            }
        }
        if (citySupply) {
            moveCargo = normalizeCargo(cargo);
            if (moveCargo.isEmpty()) {
                throw new BizException(ErrorCode.PARAM_INVALID, "请选择要运输的资源");
            }
        }

        // 带队军官（可空，07 §10）：必须是参谋部里**空闲**的军官（在编 status=2 且未任市长）
        if (officerId != null) {
            boolean freeOfficer = officerMapper.findByCityAndStatus(cityId, 2).stream()
                    .anyMatch(o -> java.util.Objects.equals(o.id, officerId) && !o.mayor);
            if (!freeOfficer) {
                throw new BizException(ErrorCode.PARAM_INVALID, "军官不空闲（不在参谋部或已任市长），无法带队");
            }
            if (officerBusy(cityId, officerId)) {
                throw new BizException(ErrorCode.STATE_CONFLICT, "军官正在其它任务中，不能重复带队");
            }
        }

        // 编成快照冻结：兵数 + 基础三维（阵法/科技 M2 扩展；军官 id 随快照冻结，战斗准备阶段加成）
        List<BattleSnapshot.Unit> snapUnits = new ArrayList<>();
        if (!citySupply) {
            for (Map.Entry<Integer, Long> e : units.entrySet()) {
                GameConfigHolder.TroopDef def = GameConfigHolder.troop(e.getKey());
                if (e.getValue() <= 0) continue;
                BattleSnapshot.Unit u = new BattleSnapshot.Unit();
                u.troopType = e.getKey();
                u.count = e.getValue();
                snapUnits.add(u);
            }
            if (snapUnits.isEmpty()) {
                throw new BizException(ErrorCode.PARAM_INVALID, "编队为空");
            }

            // 扣减城市兵量（08 §单位归属与粮食）：出征部队从城市存量出发；
            // 行军途中不耗城内粮，抵达野外后按 ×2 耗粮结算（ProductionCalculator 口径）
            for (BattleSnapshot.Unit u : snapUnits) {
                if (productionMapper.deductUnits(cityId, u.troopType, u.count) == 0) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "兵量不足："
                            + GameConfigHolder.troop(u.troopType).name + " 需要 " + u.count + "，请先征兵");
                }
            }
            productionMapper.purgeZero(cityId);
        }

        // 指挥部卡槽与兵数上限（卡槽总口径：仅移动期间占用；第六章支数/兵数表）
        int hqLevel = buildingMapper.maxLevelByType(cityId, ProductionService.TYPE_HQ);
        if (hqLevel < 1) {
            throw new BizException(ErrorCode.PARAM_INVALID, "指挥部尚未建造，无法出征");
        }
        int slots = HQ_SLOTS[Math.min(hqLevel, 10) - 1];
        if (expeditionMapper.countMoving(cityId) + 1 > slots) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "出征卡槽已满（指挥部 " + hqLevel + " 级 → " + slots + " 支，仅移动期间占用）");
        }
        long totalUnits = snapUnits.stream().mapToLong(u -> u.count).sum();
        long unitCap = HQ_UNIT_CAP[Math.min(hqLevel, 10) - 1];
        // 10.6.6 战役编组：单支出征兵数上限 +10%/级
        int techUnit = Math.max(0, Math.min(10, techEffectService.effectiveLevel(city, 12)));
        unitCap = Math.max(1L, Math.round(unitCap * (1 + 0.10 * techUnit)
                * raceBonusService.marchUnitCapMult(playerId))); // 朝蟒：单支兵数上限 +10%
        if (totalUnits > unitCap) {
            throw new BizException(ErrorCode.PARAM_INVALID,
                    "超过每支兵数上限（指挥部 " + hqLevel + " 级 → " + unitCap + " 个/支）");
        }

        // 行军测算：真实欧氏距离 + 调和平均速度 + 往返油耗（11.1/11.4）
        // 城际资源运输不占玩家部队，以 1 辆虚拟卡车作为运输队的行军基准。
        Map<Integer, Long> marchUnits = citySupply ? Map.of(3, 1L) : units;
        Map<String, Object> march = marchCalc(city, toTileId, marchUnits, officerId,
                nonCombat || cityTransfer || citySupply);
        long oilCost = (long) march.get("oilCost");
        long marchSec = (long) march.get("marchSec");

        // 可用装载量 = 总负重 − 石油消耗，≥0 才能出征（TC-EXP-001/002）。
        // 城市间调动只运兵、不携带资源，负重仅用于参考，不能因油耗高于负重而拦下 1 架飞机。
        // 与 preview 使用同一套负重口径：必须计入「野战携行」科技的负重加成。
        long carry = ((Number) march.get("load")).longValue() - oilCost;
        if (carry < 0 && !cityTransfer && !citySupply) {
            throw new BizException(ErrorCode.LOAD_EXCEEDED);
        }
        // 派遣会带部队和可选资源：资源与黄金计入本次可用载重；运输/城际补给按设计不受负重限制。
        long cargoWeight = moveCargo.values().stream().mapToLong(Long::longValue).sum();
        if (type == TYPE_DISPATCH && cargoWeight > carry) {
            throw new BizException(ErrorCode.LOAD_EXCEEDED,
                    "派遣携带资源超过部队可用载重（可用 " + carry + "，携带 " + cargoWeight + "）");
        }
        long cFood = moveCargo.getOrDefault("food", 0L);
        long cStone = moveCargo.getOrDefault("stone", 0L);
        long cOil = moveCargo.getOrDefault("oil", 0L);
        long cRare = moveCargo.getOrDefault("rare", 0L);
        long cGold = moveCargo.getOrDefault("gold", 0L);
        if (city.oil < oilCost + cOil || city.food < cFood || city.stone < cStone
                || city.rare < cRare || city.gold < cGold) {
            throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "资源不足（本次需 油" + (oilCost + cOil) + " / 粮" + cFood + " / 矿" + cStone
                            + " / 稀" + cRare + " / 金" + cGold + "）");
        }
        city.food -= cFood;
        city.stone -= cStone;
        city.oil -= oilCost + cOil;
        city.rare -= cRare;
        city.gold -= cGold;
        cityMapper.settle(city.id, city.food, city.stone, city.oil, city.rare, city.gold,
                city.idlePop, OffsetDateTime.now());

        BattleSnapshot snapshot = new BattleSnapshot();
        int fid = formationId == null ? 0 : Math.max(0, Math.min(8, formationId));
        Integer fLv = formationMapper.levelOf(playerId, fid);
        snapshot.attacker = BattleSnapshot.side(citySupply ? "运输队" : "部队", snapUnits, fid,
                fLv == null ? 1 : fLv);
        snapshot.attacker.raceId = raceBonusService.raceIdOf(playerId); // 种族随战斗快照冻结
        snapshot.attackerOfficerId = officerId; // 带队军官随快照冻结（战斗准备阶段写加成，07 §10）
        // 完整战斗快照（09 战前准备）：军官三维+技能、科技等级、阵法一次性冻结
        if (officerId != null) {
            OfficerMapper.Officer o = officerMapper.findById(officerId);
            if (o != null) {
                BattleSnapshot.Officer of = new BattleSnapshot.Officer();
                of.name = (o.nickname != null && !o.nickname.isBlank() ? o.nickname : o.name)
                        + "（" + OfficerService.TYPE_NAMES[o.type - 1] + "）";
                of.mil = o.mil;
                of.scholar = o.scholar;
                of.logi = o.logi;
                of.skills = parseSkills(o.skills);
                snapshot.attacker.officer = of;
            }
        }
        Map<String, Integer> techs = new HashMap<>();
        for (int tid = 6; tid <= 10; tid++) {
            int lv = techEffectService.effectiveLevel(city, tid);
            techs.put(tid == 6 ? "武器" : tid == 7 ? "装甲" : tid == 8 ? "火控"
                    : tid == 9 ? "推进" : "生命", lv);
        }
        snapshot.attacker.techs = techs;

        Map<String, Object> ret = new HashMap<>();
        try {
            OffsetDateTime now = OffsetDateTime.now();
            OffsetDateTime arrive = now.plusSeconds(marchSec); // T = D/V×偏移量（11.1）
            String carrying = null;
            if (type == TYPE_TRANSPORT || type == TYPE_DISPATCH || citySupply) {
                Map<String, Object> c = new LinkedHashMap<>();
                c.put("cargo", moveCargo);
                carrying = MAPPER.writeValueAsString(c);
            }
            Long id = expeditionMapper.insert(idemKey, cityId, type, city.tileId, toTileId,
                    MAPPER.writeValueAsString(snapshot), carrying, marchSec == 0 ? 0L : System.nanoTime(),
                    "MOVING", now, arrive);
            if (id == null) {
                // 幂等命中：返回首次结果（TC-API-002）
                Map<String, Object> dup = new HashMap<>();
                dup.put("duplicate", true);
                return dup;
            }
            ret.put("expeditionId", id);
            ret.put("oilCost", oilCost);
            ret.put("arriveAt", arrive.toInstant().toEpochMilli());
        } catch (BizException e) {
            throw e;
        } catch (Exception e) {
            throw new BizException(ErrorCode.SYSTEM_ERROR, e.getMessage());
        }

        // 事务提交后注册 ZSet（本骨架直接注册；生产用 TransactionSynchronization）
        settleQueue.register(RedisKeys.SETTLE_EXPEDITION, "exp:" + ret.get("expeditionId"),
                Instant.now().plusSeconds(600));
        return ret;
    }

    /** 中途撤回（US-7-3、28-决议2）：FIGHTING 前任意时刻可撤；往返石油全额返还；幂等。 */
    @Transactional
    public void retreat(long playerId, long expeditionId) {
        ExpeditionMapper.Expedition exp = expeditionMapper.findById(expeditionId);
        if (exp == null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "出征不存在");
        }
        CityMapper.City city = cityMapper.lockById(exp.cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        if (!"MOVING".equals(exp.status) && !"ARRIVED".equals(exp.status)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "当前状态不可撤回（重复撤回/已战斗/已返程）");
        }
        if ("ARRIVED".equals(exp.status)) {
            // 召回正在采集的驻军：先补齐资源并清除采集标记，再走返程。
            wildlandService.cancelCollectForExpedition(expeditionId);
            // cancelCollectForExpedition 已把最新 loot 写回 DB；必须重新读取，
            // 否则下面的 writeReturnCarrying 会用旧快照覆盖掉刚结算的资源。
            exp = expeditionMapper.findById(expeditionId);
            if (exp == null) {
                throw new BizException(ErrorCode.SYSTEM_ERROR, "召回时找不到出征记录");
            }
        }
        // 召回/撤回必须把当前编成写入 carrying.survived；否则返程到点不会还兵，
        // 运输未送达的 cargo 也要转成返程战利品，避免资源凭空消失。
        writeReturnCarrying(exp);
        // 撤回不触发战斗、不结算奖励（28-决议2）；返程时间按剩余路程 = 原行军时间（去程未抵达）
        long backSec = marchCalc(city, exp.toTileId, unitsOf(exp.composition))
                .get("marchSec") instanceof Long l ? l : 60L;
        expeditionMapper.setReturnLeg(expeditionId, "RETREATING", OffsetDateTime.now().plusSeconds(backSec));
        // 往返石油全额返还（TC-EXP-004）：按快照兵种×耗油×D×2 重算
        TileMapper.Tile from = tileMapper.findById(exp.fromTileId);
        TileMapper.Tile to = tileMapper.findById(exp.toTileId);
        double distance = (from != null && to != null)
                ? Math.sqrt(Math.pow(to.x - from.x, 2) + Math.pow(to.y - from.y, 2)) : 0;
        double oilPerGrid = 0;
        for (Map.Entry<Integer, Long> en : unitsOf(exp.composition).entrySet()) {
            oilPerGrid += GameConfigHolder.troop(en.getKey()).oilPerKm * en.getValue();
        }
        long oilRefund = (long) Math.floor(oilPerGrid * distance * 2 * (isOwnTarget(city, to) ? 0.5 : 1.0));
        cityMapper.settle(city.id, city.food, city.stone, city.oil + oilRefund, city.rare, city.gold,
                city.idlePop, OffsetDateTime.now());
    }

    /** 携带资源白名单：四种基础资源 + 黄金；忽略 0/负数/未知键 */
    private static Map<String, Long> normalizeCargo(Map<String, Long> raw) {
        Map<String, Long> out = new LinkedHashMap<>();
        for (String k : List.of("food", "stone", "oil", "rare", "gold")) {
            long v = raw == null ? 0L : Math.max(0L, raw.getOrDefault(k, 0L));
            if (v > 0) out.put(k, v);
        }
        return out;
    }

    /** 目的地现有驻军（ARRIVED 且有幸存部队） */
    private List<ExpeditionMapper.Expedition> garrisonsAt(long cityId, long tileId) {
        List<ExpeditionMapper.Expedition> out = new ArrayList<>();
        for (ExpeditionMapper.Expedition e : expeditionMapper.findArrivedAt(cityId, tileId)) {
            if (!unitsOf(e.composition).isEmpty()) out.add(e);
        }
        return out;
    }

    /** 撤回/召回的携带物快照：保存当前兵力和返程资源，供 settleReturn 归还。 */
    private void writeReturnCarrying(ExpeditionMapper.Expedition exp) {
        try {
            JsonNode old = MAPPER.readTree(exp.carrying == null ? "{}" : exp.carrying);
            ObjectNode root = old.isObject() ? (ObjectNode) old : MAPPER.createObjectNode();
            // 战败/攻打后的真实幸存数已经在 settlement 写进 carrying.survived。
            // 召回时若用原始 composition 覆盖，会把战损兵“复活”（例如 59,502 -> 55,055 又变回 59,502）。
            // 仅当从未写过 survived（纯 MOVING 的运输/派遣）才回退到原始编成。
            if (!root.has("survived") || !root.get("survived").isObject()) {
                root.set("survived", MAPPER.valueToTree(unitsOf(exp.composition)));
            }
            if (!root.has("loot") || !root.get("loot").isObject()) root.putObject("loot");
            ObjectNode loot = (ObjectNode) root.get("loot");
            // 采集标记必须在召回时清除，避免旧快照把已结束的采集重新写回。
            root.remove("collect");
            JsonNode cargo = root.get("cargo");
            if (cargo != null && cargo.isObject()) {
                cargo.fields().forEachRemaining(f -> loot.put(f.getKey(),
                        loot.path(f.getKey()).asLong(0) + f.getValue().asLong(0)));
                root.remove("cargo");
            }
            expeditionMapper.updateCarrying(exp.id, MAPPER.writeValueAsString(root));
        } catch (Exception ex) {
            throw new BizException(ErrorCode.SYSTEM_ERROR, "返程物资快照失败");
        }
    }

    /** 同一军官同一时间只能在一处生效：检查本城活跃远征快照里的 attackerOfficerId。 */
    private boolean officerBusy(long cityId, long officerId) {
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(cityId)) {
            try {
                long id = MAPPER.readTree(e.composition == null ? "{}" : e.composition)
                        .path("attackerOfficerId").asLong(0);
                if (id == officerId) return true;
            } catch (Exception ignored) {
            }
        }
        return false;
    }

    /** 展示用兵力：抵达/战斗后的实际幸存数在 carrying.survived，途中才用原始编成。 */
    private Map<Integer, Long> displayUnits(ExpeditionMapper.Expedition e) {
        if (e.carrying != null) {
            try {
                JsonNode survived = MAPPER.readTree(e.carrying).path("survived");
                if (survived.isObject() && survived.size() > 0) {
                    Map<Integer, Long> out = new LinkedHashMap<>();
                    survived.fields().forEachRemaining(f -> {
                        long count = f.getValue().asLong(0);
                        if (count > 0) out.put(Integer.parseInt(f.getKey()), count);
                    });
                    if (!out.isEmpty()) return out;
                }
            } catch (Exception ignored) {
            }
        }
        return unitsOf(e.composition);
    }

    /** 解析编成快照为 兵种→数量 */
    private Map<Integer, Long> unitsOf(String composition) {
        Map<Integer, Long> m = new java.util.TreeMap<>();
        try {
            BattleSnapshot snap = MAPPER.readValue(composition, BattleSnapshot.class);
            if (snap.attacker != null && snap.attacker.units != null) {
                for (BattleSnapshot.Unit u : snap.attacker.units) m.put(u.troopType, u.count);
            }
        } catch (Exception ignored) {
        }
        return m;
    }

    /** 军官技能 JSON（[{id,level}]）→ 快照结构 */
    private List<Map<String, Integer>> parseSkills(String json) {
        List<Map<String, Integer>> out = new ArrayList<>();
        try {
            com.fasterxml.jackson.databind.JsonNode arr = MAPPER.readTree(json == null ? "[]" : json);
            for (com.fasterxml.jackson.databind.JsonNode n : arr) {
                out.add(Map.of("id", n.path("id").asInt(), "level", n.path("level").asInt(1)));
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    /** 指挥部视图：卡槽占用 + 在途/驻扎部队（仅移动占槽，06/卡槽总口径） */
    @Transactional
    public Map<String, Object> hqView(long playerId, long cityId) {
        CityMapper.City city = cityMapper.lockById(cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        int hqLevel = buildingMapper.maxLevelByType(cityId, ProductionService.TYPE_HQ);
        List<Map<String, Object>> items = new ArrayList<>();
        int occupied = 0;
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(cityId)) {
            boolean moving = "MOVING".equals(e.status) || "FIGHTING".equals(e.status)
                    || "RETURNING".equals(e.status) || "RETREATING".equals(e.status);
            if (moving) occupied++;
            TileMapper.Tile from = tileMapper.findById(e.fromTileId);
            TileMapper.Tile to = tileMapper.findById(e.toTileId);
            Map<String, Object> m = new HashMap<>();
            m.put("id", e.id);
            m.put("type", e.type);
            m.put("status", e.status);
            m.put("fromX", from != null ? from.x : 0);
            m.put("fromY", from != null ? from.y : 0);
            m.put("fromCityName", city.name);
            m.put("toX", to != null ? to.x : 0);
            m.put("toY", to != null ? to.y : 0);
            if (to == null) {
                m.put("toTerrainName", "未知地块");
                m.put("toStatus", 0);
                m.put("toLabel", "未知地块");
            } else {
                String terrain = WildlandBonus.terrainName(to.terrain);
                String label;
                if (to.status == 2) {
                    CityMapper.City dst = cityMapper.findByTileId(to.id);
                    label = dst != null && dst.name != null && !dst.name.isBlank()
                            ? dst.name + "（城市）" : "城市";
                    m.put("toCityName", dst != null ? dst.name : null);
                } else if (to.status == 3) {
                    label = java.util.Objects.equals(to.ownerCityId, cityId)
                            ? "己方·" + terrain : "敌方·" + terrain;
                } else if (to.status == 4) {
                    label = "寇·" + terrain;
                } else {
                    label = terrain;
                }
                m.put("toTerrainName", terrain);
                m.put("toStatus", to.status);
                m.put("toLabel", label);
            }
            m.put("units", displayUnits(e));
            m.put("departAt", e.departAt.toInstant().toEpochMilli());
            long endMs = 0;
            if ("MOVING".equals(e.status) && e.arriveAt != null) endMs = e.arriveAt.toInstant().toEpochMilli();
            if (("RETURNING".equals(e.status) || "RETREATING".equals(e.status)) && e.returnAt != null) {
                endMs = e.returnAt.toInstant().toEpochMilli();
            }
            m.put("endAt", endMs);
            m.put("canRetreat", "MOVING".equals(e.status) || "ARRIVED".equals(e.status));
            items.add(m);
        }
        TileMapper.Tile homeTile = tileMapper.findById(city.tileId);
        int homeX = homeTile != null ? homeTile.x : 0;
        int homeY = homeTile != null ? homeTile.y : 0;
        for (PhantomMapper.ActiveRow b : phantomMapper.activeByCity(cityId)) {
            occupied++;
            Map<String, Long> units = new LinkedHashMap<>();
            try {
                JsonNode arr = MAPPER.readTree(b.payload == null ? "{}" : b.payload).path("attacker");
                if (arr.isArray()) {
                    for (JsonNode u : arr) {
                        int type = u.path("type").asInt();
                        long count = u.path("count").asLong(0);
                        if (type > 0 && count > 0) units.merge(String.valueOf(type), count, Long::sum);
                    }
                }
            } catch (Exception ignored) {
            }
            Map<String, Object> m = new HashMap<>();
            m.put("id", -b.id);
            m.put("type", 9);
            m.put("status", "PENDING".equals(b.result) ? "FIGHTING" : "RETURNING");
            m.put("fromX", homeX);
            m.put("fromY", homeY);
            m.put("fromCityName", city.name);
            m.put("toX", 0);
            m.put("toY", 0);
            m.put("toTerrainName", "域外黑洞");
            m.put("toLabel", "域外黑洞");
            m.put("phantom", true);
            m.put("units", units);
            long end = b.returnAt == null ? 0 : b.returnAt.toInstant().toEpochMilli();
            m.put("departAt", end);
            m.put("endAt", end);
            m.put("canRetreat", false);
            items.add(m);
        }
        Map<String, Object> ret = new HashMap<>();
        ret.put("hqLevel", hqLevel);
        ret.put("slots", hqLevel >= 1 && hqLevel <= 10 ? HQ_SLOTS[hqLevel - 1] : 0);
        ret.put("occupied", occupied);
        ret.put("expeditions", items);
        return ret;
    }
}
