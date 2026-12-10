package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.application.OfficerService;
import com.ag.config.GameConfigHolder;
import com.ag.domain.battle.BattleEngine;
import com.ag.domain.battle.BattleSnapshot;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.DefenseMapper;
import com.ag.infra.mapper.ExpeditionMapper;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.OfficerMapper;
import com.ag.infra.mapper.KouMapper;
import com.ag.infra.mapper.ProductionMapper;
import com.ag.infra.mapper.ReportMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.context.annotation.Lazy;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Propagation;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;

/**
 * 出征到点结算（01 §8/§11、09-战斗系统）：
 * 去程到点 → 目的地战斗（BattleEngine 纯函数，seed 重放）→ 战报入库（battle_report JSONB）
 * → 掠夺胜利按「野地掠夺奖励」结算战利品 → 返程移动（占卡槽）→ 回城发幸存部队与战利品。
 * 卡槽口径：去程/返程各占 1 槽；战斗瞬时完成（M1）；征服成功留驻不占槽。
 */
@Service
public class ExpeditionSettleService {

    private static final Logger log = LoggerFactory.getLogger(ExpeditionSettleService.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final ExpeditionMapper expeditionMapper;
    private final KouMapper kouMapper;
    private final TileMapper tileMapper;
    private final CityMapper cityMapper;
    private final ReportMapper reportMapper;
    private final ProductionMapper productionMapper;
    private final ItemMapper itemMapper;
    private final KouRespawnService kouRespawnService;
    private final DefenseMapper defenseMapper;
    private final OfficerMapper officerMapper;
    private final BuildingMapper buildingMapper;
    private final TechEffectService techEffectService;
    private final OfficerService officerService;
    private final LiveBattleService liveBattleService;
    private final HospitalService hospitalService;
    private final RaceBonusService raceBonusService;

    public ExpeditionSettleService(ExpeditionMapper expeditionMapper, KouMapper kouMapper,
                                   TileMapper tileMapper, CityMapper cityMapper,
                                   ReportMapper reportMapper, ProductionMapper productionMapper,
                                   ItemMapper itemMapper, KouRespawnService kouRespawnService,
                                   DefenseMapper defenseMapper, OfficerMapper officerMapper,
                                   BuildingMapper buildingMapper, TechEffectService techEffectService,
                                   OfficerService officerService,
                                   @Lazy LiveBattleService liveBattleService, HospitalService hospitalService,
                                   RaceBonusService raceBonusService) {
        this.expeditionMapper = expeditionMapper;
        this.kouMapper = kouMapper;
        this.tileMapper = tileMapper;
        this.cityMapper = cityMapper;
        this.reportMapper = reportMapper;
        this.productionMapper = productionMapper;
        this.itemMapper = itemMapper;
        this.kouRespawnService = kouRespawnService;
        this.defenseMapper = defenseMapper;
        this.officerMapper = officerMapper;
        this.buildingMapper = buildingMapper;
        this.techEffectService = techEffectService;
        this.officerService = officerService;
        this.liveBattleService = liveBattleService;
        this.hospitalService = hospitalService;
        this.raceBonusService = raceBonusService;
    }

    /** 定时入口（scheduler 每 5s 调一次）；事务必须包住 findDue→lock，否则 self-invocation 会让 REQUIRES_NEW 失效。 */
    @Transactional
    public int settleDue(int limit) {
        int done = 0;
        for (ExpeditionMapper.Expedition e : expeditionMapper.findDueArrivals(OffsetDateTime.now(), limit)) {
            if (settleArrival(e)) done++;
        }
        for (ExpeditionMapper.Expedition e : expeditionMapper.findDueReturns(OffsetDateTime.now(), limit)) {
            if (settleReturn(e)) done++;
        }
        return done;
    }

    // ---------------------------------------------------------------- 去程到点：战斗 + 战报

    @Transactional(propagation = Propagation.REQUIRES_NEW)
    public boolean settleArrival(ExpeditionMapper.Expedition e) {
        try {
            ExpeditionMapper.Expedition fresh = expeditionMapper.lockById(e.id);
            if (fresh == null || !"MOVING".equals(fresh.status)) return false;
            doArrival(fresh);
            return true;
        } catch (Exception ex) {
            log.error("出征结算失败 id={}", e.id, ex);
            return false;
        }
    }

    private void doArrival(ExpeditionMapper.Expedition e) {
        TileMapper.Tile tile = tileMapper.findById(e.toTileId);
        if (tile == null) {
            expeditionMapper.finish(e.id);
            return;
        }

        // 城际资源运输：系统运输队抵达后把资源并入目标城市，不返程、不生成战报。
        if (e.type == ExpeditionService.TYPE_CITY_SUPPLY) {
            doCitySupply(e, tile);
            return;
        }

        // 城市间部队调动：抵达后并入目标城市，不返程、不生成战报。
        if (e.type == ExpeditionService.TYPE_TRANSFER) {
            doCityTransfer(e, tile);
            return;
        }

        // 非战斗任务：派遣/运输/采集，不生成战报、不触发守军
        if (e.type == ExpeditionService.TYPE_DISPATCH) {
            // 派遣抵达即驻扎：把当前编成写入 carrying.survived，召回时才能原样还兵。
            JsonNode carrying = readCarrying(e);
            // 派遣可选携带资源：抵达后并入新驻军的携带池，不能丢在行军快照的 cargo 里。
            Map<String, Long> loot = readResources(carrying.path("loot"));
            readResources(carrying.path("cargo")).forEach((k, v) -> loot.merge(k, v, Long::sum));
            writeCarrying(e, unitsOf(e.composition), loot, carrying.path("collect"));
            expeditionMapper.markArrived(e.id);
            return;
        }
        if (e.type == ExpeditionService.TYPE_TRANSPORT) {
            doTransport(e);
            return;
        }
        if (e.type == ExpeditionService.TYPE_COLLECT) {
            doCollect(e);
            return;
        }

        // 寇记录只对 status=4 的据点有效；征服后要清除，避免残留记录污染后续战斗
        KouMapper.Kou kouAtTarget = tile.status == 4 ? kouMapper.findByTile(tile.id) : null;

        // 编成快照（冻结）+ 守军快照（kou 表；仅寇的征服战附城墙/城防）
        BattleSnapshot snap = readSnapshot(e.composition);
        // 寇征服与玩家城市征服都是城防战；普通野地/有主野地征服只打守军，不带城墙/城防。
        snap.conquest = e.type == ExpeditionService.TYPE_CONQUER
                && (kouAtTarget != null || tile.status == 2);
        snap.maxRounds = e.type == ExpeditionService.TYPE_RECON ? 5 : 30; // 侦查 5 回合上限（09）
        BattleSnapshot.Side defender = buildDefender(tile.id, tile.level, tile.status, tile.terrain, snap.conquest);
        snap.defender = defender;

        long seed = e.seed != 0 ? e.seed : System.nanoTime();

        // 实时战斗：抵达后进入 10 秒准备；战斗以 30 秒/回合推进，观战/指挥由 LiveBattleService 管理。
        // 同一目标地块的后续部队排队，前一场结束才开下一场。
        CityMapper.City owner = cityMapper.findById(e.cityId);
        if (owner == null) {
            expeditionMapper.finish(e.id);
            return;
        }
        LiveBattleService.LiveBattle lb = new LiveBattleService.LiveBattle();
        lb.expedition = e;
        lb.tile = tile;
        lb.kou = kouAtTarget;
        lb.snapshot = snap;
        lb.seed = seed;
        lb.cityId = e.cityId;
        lb.playerId = owner.playerId;
        lb.intel = e.type == ExpeditionService.TYPE_RECON
                ? buildScoutIntel(e, tile, snap, owner) : null;
        lb.basePayload = liveBasePayload(e, tile, snap, owner);
        lb.reportId = reportMapper.insertReturning(e.cityId, e.type, seed,
                MAPPER.valueToTree(lb.basePayload).toString());
        expeditionMapper.markFighting(e.id);
        liveBattleService.enqueue(lb);
        return;

    }

    // ---------------------------------------------------------------- 非战斗任务：运输/采集

    /**
     * 城市间部队调动：抵达己方城市后把幸存编成并入目标城市；
     * 带队军官一并转入目标城。若目标城已不存在（异常），按原路返程，避免部队消失。
     */
    private void doCityTransfer(ExpeditionMapper.Expedition e, TileMapper.Tile tile) {
        Map<Integer, Long> units = unitsOf(e.composition);
        CityMapper.City source = cityMapper.findById(e.cityId);
        CityMapper.City dest = cityMapper.findByTileId(tile.id);
        if (source == null || dest == null || dest.playerId != source.playerId) {
            writeCarrying(e, units, new LinkedHashMap<>());
            returnHome(e, units);
            return;
        }
        units.forEach((type, count) -> productionMapper.addUnits(dest.id, type, count));
        long officerId = 0;
        try {
            officerId = MAPPER.readTree(e.composition == null ? "{}" : e.composition)
                    .path("attackerOfficerId").asLong(0);
        } catch (Exception ignored) {
        }
        if (officerId > 0) {
            officerMapper.transferToCity(officerId, dest.id);
        }
        expeditionMapper.finish(e.id);
    }

    /** 城际资源运输：系统运输队抵达目标城后把资源直接入城，不返程。 */
    private void doCitySupply(ExpeditionMapper.Expedition e, TileMapper.Tile tile) {
        CityMapper.City source = cityMapper.findById(e.cityId);
        CityMapper.City dest = cityMapper.findByTileId(tile.id);
        Map<String, Long> cargo = readResources(readCarrying(e).path("cargo"));
        if (dest == null || source == null || dest.playerId != source.playerId) {
            // 目标城异常消失：资源退回出发城，避免凭空消失。
            if (source != null) creditCity(source, cargo);
            expeditionMapper.finish(e.id);
            return;
        }
        creditCity(dest, cargo);
        expeditionMapper.finish(e.id);
    }

    private void creditCity(CityMapper.City city, Map<String, Long> cargo) {
        if (cargo.isEmpty()) return;
        CityMapper.City locked = cityMapper.lockById(city.id);
        cityMapper.settle(locked.id,
                locked.food + cargo.getOrDefault("food", 0L),
                locked.stone + cargo.getOrDefault("stone", 0L),
                locked.oil + cargo.getOrDefault("oil", 0L),
                locked.rare + cargo.getOrDefault("rare", 0L),
                locked.gold + cargo.getOrDefault("gold", 0L),
                locked.idlePop, OffsetDateTime.now());
    }

    /** 运输：把 cargo 并入目的地驻军携带池；部队空手返程。目的地无驻军则原样带回。 */
    private void doTransport(ExpeditionMapper.Expedition e) {
        Map<Integer, Long> survived = unitsOf(e.composition);
        Map<String, Long> cargo = readResources(readCarrying(e).path("cargo"));
        List<ExpeditionMapper.Expedition> garrisons = garrisonsAt(e);
        if (garrisons.isEmpty()) {
            // 目的地驻军中途被召回：资源原路带回，避免凭空消失
            writeCarrying(e, survived, cargo);
            returnHome(e, survived);
            return;
        }
        ExpeditionMapper.Expedition target = garrisons.get(0);
        JsonNode targetCarrying = readCarrying(target);
        Map<String, Long> loot = readResources(targetCarrying.path("loot"));
        cargo.forEach((k, v) -> loot.merge(k, v, Long::sum));
        writeCarrying(target, unitsOf(target.composition), loot, targetCarrying.path("collect"));
        writeCarrying(e, survived, new LinkedHashMap<>());
        returnHome(e, survived);
    }

    /** 采集：把目的地全部驻军的携行资源转入本队；空手去、满载回。 */
    private void doCollect(ExpeditionMapper.Expedition e) {
        Map<Integer, Long> survived = unitsOf(e.composition);
        Map<String, Long> loot = new LinkedHashMap<>();
        for (ExpeditionMapper.Expedition g : garrisonsAt(e)) {
            JsonNode gCarrying = readCarrying(g);
            Map<String, Long> gLoot = readResources(gCarrying.path("loot"));
            gLoot.forEach((k, v) -> loot.merge(k, v, Long::sum));
            writeCarrying(g, unitsOf(g.composition), new LinkedHashMap<>(), gCarrying.path("collect"));
        }
        writeCarrying(e, survived, loot);
        returnHome(e, survived);
    }

    private List<ExpeditionMapper.Expedition> garrisonsAt(ExpeditionMapper.Expedition e) {
        List<ExpeditionMapper.Expedition> out = new ArrayList<>();
        for (ExpeditionMapper.Expedition g : expeditionMapper.findArrivedAt(e.cityId, e.toTileId)) {
            if (!unitsOf(g.composition).isEmpty()) out.add(g);
        }
        return out;
    }

    private void returnHome(ExpeditionMapper.Expedition e, Map<Integer, Long> survived) {
        TileMapper.Tile from = tileMapper.findById(e.fromTileId);
        TileMapper.Tile to = tileMapper.findById(e.toTileId);
        long backSec = marchSeconds(from, to, survived);
        expeditionMapper.setReturnLeg(e.id, "RETURNING", OffsetDateTime.now().plusSeconds(backSec));
    }

    private JsonNode readCarrying(ExpeditionMapper.Expedition e) {
        try {
            return MAPPER.readTree(e.carrying == null ? "{}" : e.carrying);
        } catch (Exception ex) {
            throw new IllegalStateException(ex);
        }
    }

    private Map<String, Long> readResources(JsonNode n) {
        Map<String, Long> out = new LinkedHashMap<>();
        for (String k : List.of("food", "stone", "oil", "rare", "gold")) {
            long v = n.path(k).asLong(0);
            if (v > 0) out.put(k, v);
        }
        return out;
    }

    private Map<Integer, Long> unitsOf(String composition) {
        Map<Integer, Long> out = new TreeMap<>();
        try {
            BattleSnapshot snap = readSnapshot(composition);
            if (snap.attacker != null && snap.attacker.units != null) {
                for (BattleSnapshot.Unit u : snap.attacker.units) {
                    if (u.count > 0) out.merge(u.troopType, u.count, Long::sum);
                }
            }
        } catch (Exception ignored) {
        }
        return out;
    }

    // ---------------------------------------------------------------- 返程到点：发部队 + 战利品

    @Transactional(propagation = Propagation.REQUIRES_NEW)
    public boolean settleReturn(ExpeditionMapper.Expedition e) {
        try {
            ExpeditionMapper.Expedition fresh = expeditionMapper.lockById(e.id);
            if (fresh == null || (!"RETURNING".equals(fresh.status) && !"RETREATING".equals(fresh.status))) return false;
            CityMapper.City city = cityMapper.lockById(fresh.cityId);
            JsonNode c = MAPPER.readTree(fresh.carrying == null ? "{}" : fresh.carrying);
            long food = 0, stone = 0, oil = 0, rare = 0, gold = 0;
            JsonNode loot = c.path("loot");
            food = loot.path("food").asLong(0);
            stone = loot.path("stone").asLong(0);
            oil = loot.path("oil").asLong(0);
            rare = loot.path("rare").asLong(0);
            gold = loot.path("gold").asLong(0);
            JsonNode survived = c.path("survived");
            if (survived.isObject()) {
                survived.fields().forEachRemaining(f -> productionMapper.addUnits(
                        fresh.cityId, Integer.parseInt(f.getKey()), f.getValue().asLong(0)));
            }
            cityMapper.settle(fresh.cityId, city.food + food, city.stone + stone,
                    city.oil + oil, city.rare + rare, city.gold + gold, city.idlePop, OffsetDateTime.now());
            expeditionMapper.finish(fresh.id);
            return true;
        } catch (Exception ex) {
            log.error("返程结算失败 id={}", e.id, ex);
            return false;
        }
    }

    // ---------------------------------------------------------------- 内部工具

    private BattleSnapshot readSnapshot(String json) {
        try {
            return MAPPER.readValue(json, BattleSnapshot.class);
        } catch (Exception ex) {
            throw new IllegalStateException(ex);
        }
    }

    /**
     * 守军快照（01 §5 / 13.12 / 09 战前准备）：有寇记录 → kou 表四重随机快照；
     * 无寇记录的野地 → 按寇同口径临时生成（不入库）。
     * 征服战（conquer=true）附带城墙 + 城防武器（09 城防战规则；掠夺不触发城防）。
     */
    private BattleSnapshot.Side buildDefender(long tileId, int level, int tileStatus, int terrain, boolean conquer) {
        // 玩家城市被攻击（04 城防系统 / 09 城防战规则）：守军 = 城市存量部队 + 市长；
        // 征服战才附带城墙与城防武器（掠夺城市不触发城防）
        CityMapper.City defCity = cityMapper.findByTileId(tileId);
        if (defCity != null) {
            return buildCityDefender(defCity, conquer);
        }
        List<BattleSnapshot.Unit> units = new ArrayList<>();
        String name = "野地守军";
        int formationId = 0;
        int kouLevel = Math.max(1, level);
        // 只有真正的寇地块（status=4）才读取 kou 快照；已占领野地即使残留旧 kou 行也不能再当寇。
        KouMapper.Kou kou = tileStatus == 4 ? kouMapper.findByTile(tileId) : null;
        if (kou != null) kouLevel = kou.level;
        final int snapshotLevel = kouLevel;
        final boolean kouCoastal = kou != null && kou.coastal;
        boolean kouConquest = conquer && kou != null;
        boolean kouBroken = kou != null && kou.broken;
        if (kou != null && !kouBroken && kou.troops != null) {
            try {
                JsonNode t = MAPPER.readTree(kou.troops);
                t.fields().forEachRemaining(f -> {
                    int type = Integer.parseInt(f.getKey());
                    long count = f.getValue().asLong(0);
                    // PVE 守军不参与战斗的兵种：卡车、侦察机；旧快照也在这里过滤掉。
                    if (count > 0 && KouRespawnService.isPveCombatUnit(type)
                            && (kouCoastal || KouRespawnService.isWildlandTroopAllowed(type, snapshotLevel, terrain))) {
                        BattleSnapshot.Unit u = new BattleSnapshot.Unit();
                        u.troopType = type;
                        u.count = count;
                        units.add(u);
                    }
                });
                formationId = kou.formationId;
            } catch (Exception ignored) {
            }
        }
        if (units.isEmpty() && !kouBroken) {
            // 兜底：寇用寇的高数值，普通野地用减半后的野地数值，避免野地误吃寇的兵力
            Map<String, Object> troops = kou != null
                    ? kouRespawnService.randomTroops(kouLevel, kouCoastal)
                    : kouRespawnService.randomWildlandTroops(kouLevel, terrain);
            for (Map.Entry<String, Object> en : troops.entrySet()) {
                int type = Integer.parseInt(en.getKey());
                if (!KouRespawnService.isPveCombatUnit(type)) continue;
                BattleSnapshot.Unit u = new BattleSnapshot.Unit();
                u.troopType = type;
                u.count = ((Number) en.getValue()).longValue();
                units.add(u);
            }
        }
        // 守军军官（寇将：三维 + 技能，07 §5.3）；已破窗口内没有军官。
        String officerJson = (kou != null && !kouBroken) ? kou.officer : null;
        JsonNode o = null;
        if (!kouBroken) {
            if (officerJson == null) {
                o = MAPPER.valueToTree(kou != null
                        ? kouRespawnService.randomOfficer(kouLevel)
                        : officerService.randomFieldOfficer(kouLevel));
            } else {
                try {
                    o = MAPPER.readTree(officerJson);
                } catch (Exception ignored) {
                }
            }
        }
        BattleSnapshot.Officer officer = null;
        if (o != null && o.hasNonNull("name")) {
            officer = new BattleSnapshot.Officer();
            officer.name = o.get("name").asText();
            officer.mil = o.path("str").asInt(10);
            officer.scholar = o.path("wis").asInt(10);
            officer.logi = o.path("lead").asInt(10);
            List<Map<String, Integer>> skills = new ArrayList<>();
            if (o.has("skills")) {
                for (JsonNode sk : o.get("skills")) {
                    skills.add(Map.of("id", sk.path("id").asInt(), "level", sk.path("level").asInt(1)));
                }
            }
            officer.skills = skills;
            name = (kou != null ? "寇·Lv" + kouLevel + "·" : "野地守军·") + officer.name;
        } else {
            name = kou != null ? "寇·Lv" + kouLevel : "野地守军";
        }
        BattleSnapshot.Side s = new BattleSnapshot.Side();
        s.name = name;
        s.units = units;
        s.formationId = formationId;
        s.formationLevel = 1;
        s.officer = officer;
        // 寇科技 = 寇等级（13 章）；普通野地走低配规则：1~5 级按等级，6 级以上统一 Lv1
        int defenderTech = kou != null ? kouLevel : KouRespawnService.wildlandTechLevel(kouLevel);
        s.techs = Map.of("武器", defenderTech, "装甲", defenderTech, "火控", defenderTech,
                "推进", defenderTech, "生命", defenderTech);
        // 只有「寇 + 征服」才附带城墙/城防；普通野地只有守军（01 §8、13.6）
        if (kouConquest) {
            // 已破窗口：守军/城防已清空，只剩 30% 血量城墙；未破则按快照满血参战。
            int wallLevel = kouLevel;
            double wallState = 1.0;
            if (kouBroken) {
                s.defense = new ArrayList<>();
                wallState = kou.wallState > 0 ? kou.wallState : 0.30;
            } else {
                JsonNode def = null;
                String defenseJson = kou.defense;
                if (defenseJson == null) {
                    def = MAPPER.valueToTree(kouRespawnService.randomDefense(kouLevel));
                } else {
                    try {
                        def = MAPPER.readTree(defenseJson);
                    } catch (Exception ignored) {
                    }
                }
                wallLevel = def != null ? def.path("wallLevel").asInt(kouLevel) : kouLevel;
                List<BattleSnapshot.DefenseWeapon> ws = new ArrayList<>();
                JsonNode weapons = def != null ? def.path("weapons") : null;
                if (weapons != null && weapons.isObject()) {
                    weapons.fields().forEachRemaining(f -> {
                        BattleSnapshot.DefenseWeapon w = defenseWeapon(f.getKey());
                        if (w != null) {
                            w.count = f.getValue().asLong(0);
                            ws.add(w);
                        }
                    });
                }
                s.defense = ws;
            }
            // 城墙：基础 130000×等级²×(1+0.35×耐久科技)；装甲 0（10 万歼击机实测：装甲 100 时单兵真实伤害被
            // max(0, atk×衰减×类型加成 − 装甲) 完全吸收，低攻高倍率兵种打不动城墙；2026-12-10 确认装甲 0 为定稿，
            // 城墙强度改由血量承载，基础血量较原 100000 上调 30%）。
            s.wallHp = Math.max(1, Math.round(130000.0 * wallLevel * wallLevel * (1 + 0.35 * kouLevel) * wallState));
            s.wallArmor = 0L;
        }
        return s;
    }

    /** 城防武器单座基础值（04 表） */
    /**
     * 玩家城市守军（04 城防系统 / 09 城防战规则）：
     * 城市存量部队全员参战；市长为带队军官；阵法默认普通（0）；
     * 征服战附带城墙（血量 = 130000×等级² ×(1+0.35×城墙耐久科技)，装甲 0）与城防武器存量。
     */
    private BattleSnapshot.Side buildCityDefender(CityMapper.City city, boolean conquer) {
        List<BattleSnapshot.Unit> units = new ArrayList<>();
        for (ProductionMapper.UnitRow u : productionMapper.unitsOfCity(city.id)) {
            if (u.unitCount > 0) {
                BattleSnapshot.Unit unit = new BattleSnapshot.Unit();
                unit.troopType = u.unitType;
                unit.count = u.unitCount;
                units.add(unit);
            }
        }
        BattleSnapshot.Side s = new BattleSnapshot.Side();
        s.name = city.name;
        s.raceId = raceBonusService.raceIdOf(city.playerId); // 守方种族随快照冻结，PvP 才吃克制
        s.units = units;
        s.formationId = 0;
        s.formationLevel = 1;
        // 市长（07 §10 战斗准备阶段写加成）
        if (city.mayorOfficerId != null) {
            OfficerMapper.Officer mo = officerMapper.findById(city.mayorOfficerId);
            if (mo != null) {
                BattleSnapshot.Officer of = new BattleSnapshot.Officer();
                of.name = (mo.nickname != null && !mo.nickname.isBlank() ? mo.nickname : mo.name)
                        + "（" + OfficerService.TYPE_NAMES[mo.type - 1] + "）";
                of.mil = mo.mil;
                of.scholar = mo.scholar;
                of.logi = mo.logi;
                List<Map<String, Integer>> skills = new ArrayList<>();
                try {
                    com.fasterxml.jackson.databind.JsonNode arr = MAPPER.readTree(mo.skills == null ? "[]" : mo.skills);
                    for (com.fasterxml.jackson.databind.JsonNode n : arr) {
                        skills.add(Map.of("id", n.path("id").asInt(), "level", n.path("level").asInt(1)));
                    }
                } catch (Exception ignored) {
                }
                of.skills = skills;
                s.officer = of;
                s.name = city.name + "·" + of.name;
            }
        }
        // 守军科技 = 城主玩家科技等级（军事 6-10：武器/装甲/火控/推进/生命）
        Map<String, Integer> techs = new LinkedHashMap<>();
        for (int tid = 6; tid <= 10; tid++) {
            int lv = techEffectService.effectiveLevel(city, tid);
            techs.put(tid == 6 ? "武器" : tid == 7 ? "装甲" : tid == 8 ? "火控"
                    : tid == 9 ? "推进" : "生命", lv);
        }
        s.techs = techs;
        // 征服战：城墙 + 城防武器（掠夺城市不触发城防）
        if (conquer) {
            int wallLv = buildingMapper.maxLevelByType(city.id, 8);
            if (wallLv >= 1) {
                int wallTech = techEffectService.effectiveLevel(city, 18); // 10.6.3 城墙耐久
                s.wallHp = Math.round(130000.0 * wallLv * wallLv * (1 + 0.35 * wallTech));
                s.wallArmor = 0L;
            }
            List<BattleSnapshot.DefenseWeapon> ws = new ArrayList<>();
            for (DefenseMapper.DefenseRow r : defenseMapper.listDefense(city.id)) {
                if (r.count <= 0) continue;
                GameConfigHolder.DefenseDef d = GameConfigHolder.defense(r.weapon);
                BattleSnapshot.DefenseWeapon w = defenseWeapon(d.name);
                if (w != null) {
                    w.count = r.count;
                    ws.add(w);
                }
            }
            s.defense = ws;
        }
        return s;
    }

    private BattleSnapshot.DefenseWeapon defenseWeapon(String name) {
        return switch (name) {
            case "碉堡" -> dw(name, 300, 15, 20, 3, 0.3, 1.5, 0.5);
            case "反坦克炮" -> dw(name, 250, 20, 60, 6, 0.1, 2.5, 0.4);
            case "防空炮" -> dw(name, 200, 12, 45, 6, 2.5, 0.3, 0.5);
            case "榴弹炮阵地" -> dw(name, 400, 25, 70, 10, 0.1, 1.8, 0.3);
            case "岸防导弹" -> dw(name, 350, 18, 80, 12, 0.3, 0.4, 2.5);
            default -> null;
        };
    }

    private BattleSnapshot.DefenseWeapon dw(String name, double hp, double armor, double atk,
                                            int range, double vsAir, double vsGround, double vsSea) {
        BattleSnapshot.DefenseWeapon w = new BattleSnapshot.DefenseWeapon();
        w.name = name;
        w.hp = hp;
        w.armor = armor;
        w.atk = atk;
        w.range = range;
        w.vsAir = vsAir;
        w.vsGround = vsGround;
        w.vsSea = vsSea;
        return w;
    }

    /**
     * 寇征服奖励（13 §10）：五种资源各按单资源上限与可用装载量 1/5 取小；沿海寇奖励翻倍。
     * 2026-12-09 调整：四种资源改走 {@link #KOU_LOOT}（10 级 2,000 万封顶；9~7 平缓递减；7→6 起断崖，6~3 逐级跳水；
     * 1~3 级保持原值）；黄金不参与本次调整，继续走 {@link #KOU_GOLD} 旧口径。
     */
    private Map<String, Long> rollKouLoot(int level, boolean coastal, Map<Integer, Long> survived) {
        long cap = 0;
        for (Map.Entry<Integer, Long> en : survived.entrySet()) {
            cap += GameConfigHolder.troop(en.getKey()).load * en.getValue();
        }
        long per = cap / 5;
        int idx = Math.max(0, Math.min(9, level - 1));
        long base = KOU_LOOT[idx] * (coastal ? 2 : 1);
        long goldBase = KOU_GOLD[idx] * (coastal ? 2 : 1);
        Map<String, Long> loot = new LinkedHashMap<>();
        if (per <= 0) return loot;
        for (String k : List.of("food", "stone", "oil", "rare", "gold")) {
            long amount = Math.min("gold".equals(k) ? goldBase : base, per);
            if (amount > 0) loot.put(k, amount);
        }
        return loot;
    }

    /** 1~10 级寇：四种资源（粮/石/油/稀土）单种奖励上限，10 级 = 2,000 万。 */
    private static final long[] KOU_LOOT = {
            73_400L, 161_300L, 273_900L, 500_000L, 1_200_000L,
            3_000_000L, 8_000_000L, 11_000_000L, 15_000_000L, 20_000_000L
    };

    /** 1~10 级寇：黄金单种奖励上限，维持本次调整前的口径（13 §10）。 */
    private static final long[] KOU_GOLD = {
            73_400L, 161_300L, 273_900L, 411_600L, 574_400L,
            762_400L, 992_800L, 1_312_300L, 1_742_900L, 2_307_000L
    };

    /**
     * 寇掠夺奖励（13 §10）：只出四种资源、不出黄金；单种上限 = min(征服口径 × 30%, 300 万)（沿海 ×2），
     * 且每种携带上限 = floor(可用装载量 / 6)（征服是 /5），保证同样兵力下掠夺总量必然少于征服。
     * 300 万封顶的原因：首波守军被打掉后的 2 小时空窗期可反复掠夺，高等级寇不设天花板就会「只掠不征」。
     */
    private Map<String, Long> rollKouRaid(int level, boolean coastal, Map<Integer, Long> survived) {
        long cap = 0;
        for (Map.Entry<Integer, Long> en : survived.entrySet()) {
            cap += GameConfigHolder.troop(en.getKey()).load * en.getValue();
        }
        long per = cap / 6;
        int idx = Math.max(0, Math.min(9, level - 1));
        long base = Math.min((long) Math.floor(KOU_LOOT[idx] * KOU_RAID_RATIO), KOU_RAID_CAP) * (coastal ? 2 : 1);
        Map<String, Long> loot = new LinkedHashMap<>();
        if (per <= 0) return loot;
        for (String k : List.of("food", "stone", "oil", "rare")) {
            long amount = Math.min(base, per);
            if (amount > 0) loot.put(k, amount);
        }
        return loot;
    }

    /** 寇掠夺相对征服的单种资源系数（13 §10）：30%，避免反复掠夺比征服更划算。 */
    private static final double KOU_RAID_RATIO = 0.30;

    /** 寇掠夺单种资源硬上限（13 §10）：300 万，封顶 8 级及以上寇，抵掉 2 小时空窗期的反复刷收益。 */
    private static final long KOU_RAID_CAP = 3_000_000L;

    /** 「野地掠夺奖励」（01 §12）：地形加成资源各摇一次 B=rand(下限,上限)，R=floor(B×rand(0.7,1.3)) */
    private Map<String, Long> rollLoot(int terrain, int level, Map<Integer, Long> survived) {
        List<String> kinds = new ArrayList<>();
        switch (terrain) {
            case 1, 4 -> kinds.add("food");
            case 2 -> kinds.add("stone");
            case 5 -> kinds.add("rare");
            case 6 -> kinds.add("oil");
            case 3 -> kinds.addAll(List.of("food", "stone", "oil", "rare"));
            case 7 -> kinds.addAll(List.of("rare", "stone"));
            case 8 -> kinds.addAll(List.of("rare", "oil"));
            default -> {}
        }
        int hi = (int) Math.min(50000, Math.round(1000 * Math.pow(level, 1.7) / 100.0) * 100);
        int lo = hi / 10;
        // 可用装载量 C = 幸存部队总负重（去程油耗已一次性扣除，返程不再扣，11.4）
        long cap = 0;
        for (Map.Entry<Integer, Long> en : survived.entrySet()) {
            cap += GameConfigHolder.troop(en.getKey()).load * en.getValue();
        }

        Map<String, Long> loot = new LinkedHashMap<>();
        java.util.Random rnd = new java.util.Random();
        long total = 0;
        for (String k : kinds) {
            long b = lo + (long) (rnd.nextDouble() * (hi - lo));
            long amount = (long) Math.floor(b * (0.7 + rnd.nextDouble() * 0.6));
            if (total + amount > cap) amount = Math.max(0, cap - total);
            if (amount > 0) {
                loot.put(k, amount);
                total += amount;
            }
        }
        return loot;
    }

    /** 返程时间：用与去程相同的 11.1 公式（D/V×偏移量），V 按幸存部队调和平均 */
    private long marchSeconds(TileMapper.Tile from, TileMapper.Tile to, Map<Integer, Long> units) {
        if (from == null || to == null || units.isEmpty()) return 60;
        double distance = Math.sqrt(Math.pow(to.x - from.x, 2) + Math.pow(to.y - from.y, 2));
        long total = 0;
        double sum = 0;
        for (Map.Entry<Integer, Long> en : units.entrySet()) {
            GameConfigHolder.TroopDef def = GameConfigHolder.troop(en.getKey());
            total += en.getValue();
            sum += en.getValue() / (double) Math.max(1, def.speed);
        }
        if (total <= 0 || sum <= 0) return 60;
        return Math.max(1, (long) Math.ceil(distance / (total / sum) * (1.0 / 24) * 3600));
    }

    private void writeCarrying(ExpeditionMapper.Expedition e, Map<Integer, Long> survived, Map<String, Long> loot) {
        writeCarrying(e, survived, loot, null);
    }

    /** 保留目标驻军已有的采集快照（运输卸货不能把采集中断掉）。 */
    private void writeCarrying(ExpeditionMapper.Expedition e, Map<Integer, Long> survived,
                               Map<String, Long> loot, JsonNode collect) {
        try {
            Map<String, Object> c = new LinkedHashMap<>();
            c.put("survived", survived);
            c.put("loot", loot);
            if (collect != null && collect.isObject()) c.put("collect", collect);
            expeditionMapper.updateCarrying(e.id, MAPPER.writeValueAsString(c));
        } catch (Exception ex) {
            throw new IllegalStateException(ex);
        }
    }

    /**
     * 侦查报告快照：冻结目标归属、守军、军官、阵法、科技、城防与城市资源。
     * 这里只生成快照；是否回传由 settleLiveBattle 根据进攻方是否全灭决定。
     */
    private Map<String, Object> buildScoutIntel(ExpeditionMapper.Expedition e, TileMapper.Tile tile,
                                                BattleSnapshot snap, CityMapper.City attackerCity) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("tileX", tile.x);
        m.put("tileY", tile.y);
        m.put("tileLevel", tile.level);
        m.put("terrain", tile.terrain);
        m.put("terrainName", WildlandBonus.terrainName(tile.terrain));

        CityMapper.City targetCity = cityMapper.findByTileId(tile.id);
        CityMapper.City ownerCity = targetCity;
        if (ownerCity == null && tile.ownerCityId != null) {
            ownerCity = cityMapper.findById(tile.ownerCityId);
        }
        String playerName = null;
        if (ownerCity != null) {
            for (CityMapper.MapCity mc : cityMapper.findMapCities()) {
                if (mc.cityId == ownerCity.id) {
                    playerName = mc.playerName;
                    break;
                }
            }
        }

        String targetKind;
        if (targetCity != null) targetKind = "city";
        else if (tile.status == 4) targetKind = "kou";
        else if (tile.ownerCityId != null) targetKind = "ownedWildland";
        else targetKind = "wildland";
        m.put("targetKind", targetKind);
        m.put("targetKindLabel", switch (targetKind) {
            case "city" -> "玩家城市";
            case "kou" -> "寇据点";
            case "ownedWildland" -> "有主野地";
            default -> "无主野地";
        });

        if (ownerCity != null) {
            Map<String, Object> city = new LinkedHashMap<>();
            city.put("cityId", ownerCity.id);
            city.put("cityName", ownerCity.name);
            city.put("playerId", ownerCity.playerId);
            city.put("playerName", playerName);
            city.put("townhallLevel", ownerCity.townhallLevel);
            m.put("city", city);
            if (targetCity != null) {
                Map<String, Long> res = new LinkedHashMap<>();
                res.put("food", targetCity.food);
                res.put("stone", targetCity.stone);
                res.put("oil", targetCity.oil);
                res.put("rare", targetCity.rare);
                res.put("gold", targetCity.gold);
                m.put("cityResources", res);
                m.put("population", targetCity.population);
            }
        }

        List<Map<String, Object>> units = new ArrayList<>();
        for (BattleSnapshot.Unit u : snap.defender.units) {
            GameConfigHolder.TroopDef t = GameConfigHolder.troop(u.troopType);
            if (t == null) continue;
            Map<String, Object> one = new LinkedHashMap<>();
            one.put("troopType", u.troopType);
            one.put("name", t.name);
            one.put("count", u.count);
            units.add(one);
        }
        m.put("units", units);

        BattleSnapshot.Officer o = snap.defender.officer;
        if (o != null) {
            Map<String, Object> om = new LinkedHashMap<>();
            om.put("name", o.name);
            om.put("mil", o.mil);
            om.put("scholar", o.scholar);
            om.put("logi", o.logi);
            om.put("skills", o.skills == null ? List.of() : o.skills);
            m.put("officer", om);
        } else {
            m.put("officer", null);
        }

        // 容错获取阵法：历史脏数据可能带越界 id（如旧版 KouRespawnService 生成的 9），
        // 严格版 formation() 会抛「未知阵法」导致侦察结算事务回滚、出征永久卡在 MOVING。
        // 与战斗引擎保持一致——找不到就当普通阵，保证结算永远能完成。
        GameConfigHolder.FormationDef f = GameConfigHolder.formations().stream()
                .filter(x -> x.id == snap.defender.formationId).findFirst().orElse(null);
        Map<String, Object> fm = new LinkedHashMap<>();
        fm.put("id", snap.defender.formationId);
        fm.put("name", f == null ? "普通" : f.name);
        fm.put("level", snap.defender.formationLevel);
        m.put("formation", fm);
        m.put("techs", snap.defender.techs == null ? Map.of() : snap.defender.techs);

        if (snap.defender.wallHp > 0) {
            Map<String, Object> wall = new LinkedHashMap<>();
            wall.put("hp", snap.defender.wallHp);
            wall.put("armor", snap.defender.wallArmor);
            m.put("wall", wall);
        }
        List<Map<String, Object>> defenses = new ArrayList<>();
        List<BattleSnapshot.DefenseWeapon> defenseList = snap.defender.defense == null
                ? List.of() : snap.defender.defense;
        for (BattleSnapshot.DefenseWeapon d : defenseList) {
            Map<String, Object> one = new LinkedHashMap<>();
            one.put("name", d.name);
            one.put("count", d.count);
            one.put("atk", d.atk);
            one.put("armor", d.armor);
            one.put("hp", d.hp);
            one.put("range", d.range);
            defenses.add(one);
        }
        m.put("defense", defenses);
        m.put("defenderTechNote", "城防/城墙在侦查战中不参战；已获取到的字段来自守军快照");
        return m;
    }

    /** 实时战斗开局战报：只含目标/双方编成，回合与存活由 LiveBattleService 每回合写入。 */
    private Map<String, Object> liveBasePayload(ExpeditionMapper.Expedition e, TileMapper.Tile tile,
                                                BattleSnapshot snap, CityMapper.City owner) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("expeditionId", e.id);
        m.put("actionType", e.type);
        m.put("tileId", tile.id);
        m.put("tileX", tile.x);
        m.put("tileY", tile.y);
        m.put("tileLevel", tile.level);
        m.put("defenderName", snap.defender.name);
        m.put("winner", null);
        m.put("totalRounds", 0);
        m.put("rounds", new ArrayList<>());
        m.put("loot", Map.of());
        m.put("drops", Map.of());
        List<Map<String, Object>> aUnits = new ArrayList<>();
        for (BattleSnapshot.Unit u : snap.attacker.units) {
            GameConfigHolder.TroopDef t = GameConfigHolder.troop(u.troopType);
            aUnits.add(Map.of("type", u.troopType, "name", t == null ? "" : t.name,
                    "count", u.count, "loss", 0L, "survived", u.count));
        }
        m.put("attacker", aUnits);
        List<Map<String, Object>> dUnits = new ArrayList<>();
        for (BattleSnapshot.Unit u : snap.defender.units) {
            GameConfigHolder.TroopDef t = GameConfigHolder.troop(u.troopType);
            dUnits.add(Map.of("type", u.troopType, "name", t == null ? "" : t.name,
                    "count", u.count, "loss", 0L));
        }
        m.put("defender", dUnits);
        return m;
    }

    /** 实时战斗结束：按最终结果结算战利品、归属/驻守、返程与战报。 */
    @Transactional(propagation = Propagation.REQUIRES_NEW)
    public void settleLiveBattle(LiveBattleService.LiveBattle lb, BattleEngine.Result r) {
        ExpeditionMapper.Expedition e = lb.expedition;
        TileMapper.Tile tile = lb.tile;
        BattleSnapshot snap = lb.snapshot;
        KouMapper.Kou kouAtTarget = lb.kou;
        boolean win = "ATTACKER".equals(r.winner);

        Map<Integer, Long> survived = new TreeMap<>();
        for (BattleSnapshot.Unit u : snap.attacker.units) {
            long loss = r.attackerLossByType.getOrDefault(u.troopType, 0L);
            long left = Math.max(0, u.count - loss);
            if (left > 0) survived.merge(u.troopType, left, Long::sum);
        }

        Map<String, Long> loot = new LinkedHashMap<>();
        if (win && e.type == ExpeditionService.TYPE_RAID) {
            // 寇据点掠夺按寇奖励表结算（13 §10），普通野地仍走地形掠夺公式
            loot = kouAtTarget != null
                    ? rollKouRaid(kouAtTarget.level, kouAtTarget.coastal, survived)
                    : rollLoot(tile.terrain, tile.level, survived);
        }
        if (win && e.type == ExpeditionService.TYPE_CONQUER && kouAtTarget != null) {
            loot = rollKouLoot(kouAtTarget.level, kouAtTarget.coastal, survived);
            kouMapper.markBroken(kouAtTarget.tileId, 0.30, OffsetDateTime.now());
        }
        CityMapper.City targetCity = tile.status == 2 ? cityMapper.findByTileId(tile.id) : null;
        boolean cityConquest = win && e.type == ExpeditionService.TYPE_CONQUER
                && kouAtTarget == null && targetCity != null;
        if (cityConquest) {
            // PVP 征服：城市仍归原玩家，但资源/黄金按剩余载重带走，最高建筑降 1 级，人口清零。
            loot = lootCity(targetCity, survived);
            cityMapper.updateResources(targetCity.id,
                    Math.max(0, targetCity.food - loot.getOrDefault("food", 0L)),
                    Math.max(0, targetCity.stone - loot.getOrDefault("stone", 0L)),
                    Math.max(0, targetCity.oil - loot.getOrDefault("oil", 0L)),
                    Math.max(0, targetCity.rare - loot.getOrDefault("rare", 0L)),
                    Math.max(0, targetCity.gold - loot.getOrDefault("gold", 0L)));
            downgradeHighestBuilding(targetCity.id);
            cityMapper.updatePops(targetCity.id, 0, 0, 0);
        }
        if (win && e.type == ExpeditionService.TYPE_CONQUER && kouAtTarget == null && !cityConquest) {
            tileMapper.updateStatus(tile.id, 3, e.cityId, OffsetDateTime.now());
        }
        if (targetCity != null) {
            // PVP/城市战：守方部队损失必须从城市现有部队中扣除，否则下一场仍是满编。
            for (Map.Entry<Integer, Long> en : r.defenderLossByType.entrySet()) {
                if (GameConfigHolder.troop(en.getKey()) == null) continue;
                productionMapper.damageUnits(targetCity.id, en.getKey(), en.getValue());
            }
            productionMapper.purgeZero(targetCity.id);
        }

        Map<String, Integer> drops = new LinkedHashMap<>();
        if (win && (e.type == ExpeditionService.TYPE_RAID || e.type == ExpeditionService.TYPE_CONQUER)) {
            CityMapper.City owner = cityMapper.findById(e.cityId);
            if (owner != null) {
                int kouLevel = kouAtTarget != null ? kouAtTarget.level : 0;
                int[][] dropTable = {
                        {OfficerService.ITEM_JIANGXING, 5}, {OfficerService.ITEM_BINGSHU, 5},
                        {OfficerService.ITEM_POGE, 5}, {OfficerService.ITEM_WUDAO, 5},
                        {OfficerService.ITEM_YANWU, 5}, {OfficerService.ITEM_ZHANGONG, 10}
                };
                for (int[] d : dropTable) {
                    if (java.util.concurrent.ThreadLocalRandom.current().nextInt(100) < d[1]) {
                        itemMapper.grant(owner.playerId, d[0], 1);
                        drops.merge(GameConfigHolder.item(d[0]).name, 1, Integer::sum);
                    }
                }
                if (kouLevel >= 5
                        && java.util.concurrent.ThreadLocalRandom.current().nextInt(100) < 5) {
                    itemMapper.grant(owner.playerId, OfficerService.ITEM_ZHENChUAN, 1);
                    drops.merge(GameConfigHolder.item(OfficerService.ITEM_ZHENChUAN).name, 1, Integer::sum);
                }
            }
        }

        // 医院战损：进攻方损失归出发城市；防守方损失归目标城市/野地归属城。
        CityMapper.City defenderCity = defenderCity(tile);
        OffsetDateTime settledAt = OffsetDateTime.now();
        hospitalService.recordLosses(e.cityId, r.attackerLossByType, settledAt);
        if (defenderCity != null) {
            hospitalService.recordLosses(defenderCity.id, r.defenderLossByType, settledAt);
        }

        long officerExpGain = 0;
        if (e.type == ExpeditionService.TYPE_RAID || e.type == ExpeditionService.TYPE_CONQUER) {
            int targetLevel = kouAtTarget != null ? kouAtTarget.level : Math.max(1, tile.level);
            officerExpGain = awardOfficerExp(snap, e.cityId, win, targetLevel);
        }
        Map<String, Object> payload = buildPayload(e, tile, snap, r, survived, loot, drops);
        payload.put("officerExpGain", officerExpGain);
        Map<String, Object> live = new LinkedHashMap<>();
        live.put("status", "FINISHED");
        live.put("phase", "FINISHED");
        live.put("prepSeconds", LiveBattleService.PREP_SECONDS);
        live.put("roundSeconds", LiveBattleService.ROUND_SECONDS);
        live.put("round", r.totalRounds);
        live.put("maxRounds", snap.maxRounds);
        live.put("winner", r.winner);
        live.put("readyAt", 0);
        live.put("nextRoundAt", 0);
        live.put("queuePosition", 0);
        if (e.type == ExpeditionService.TYPE_RECON) {
            Map<String, Object> intel = lb.intel == null
                    ? new LinkedHashMap<>() : new LinkedHashMap<>(lb.intel);
            boolean available = !survived.isEmpty();
            intel.put("available", available);
            if (!available) {
                intel.put("reason", "进攻方全灭，情报未回传");
            } else {
                intel.put("result", win ? "侦查成功" : "情报已回传");
            }
            payload.put("intel", intel);
        }
        payload.put("live", live);
        payload.put("viewerSide", "ATTACKER");
        if (cityConquest) {
            Map<String, Object> punishment = new LinkedHashMap<>();
            punishment.put("cityKept", true);
            punishment.put("populationCleared", true);
            punishment.put("highestBuildingDowngraded", true);
            payload.put("punishment", punishment);
        }
        reportMapper.updatePayload(lb.reportId, MAPPER.valueToTree(payload).toString());

        // 被攻击方也要能在自己的战报中心看到这场战斗：复制一份归属到防守城市的战报。
        if (defenderCity != null && defenderCity.id != e.cityId) {
            Map<String, Object> mirror = new LinkedHashMap<>(payload);
            mirror.put("viewerSide", "DEFENDER");
            mirror.put("mirrorOf", lb.reportId);
            try {
                reportMapper.insert(defenderCity.id, e.type, e.seed, MAPPER.valueToTree(mirror).toString());
            } catch (Exception ex) {
                log.error("防守方战报复制失败 reportId={} defenderCityId={}", lb.reportId, defenderCity.id, ex);
            }
        }

        writeCarrying(e, survived, loot);
        if (win && e.type == ExpeditionService.TYPE_CONQUER && kouAtTarget == null && !cityConquest) {
            expeditionMapper.markArrived(e.id);
        } else {
            long backSec = marchSeconds(tileMapper.findById(e.fromTileId), tile, survived);
            expeditionMapper.setReturnLeg(e.id, "RETURNING", OffsetDateTime.now().plusSeconds(backSec));
        }
    }

    /** PVP 城市征服战利品：按剩余载重平均拿五类资源/黄金，受目标库存限制。 */
    private Map<String, Long> lootCity(CityMapper.City city, Map<Integer, Long> survived) {
        long cap = 0;
        for (Map.Entry<Integer, Long> en : survived.entrySet()) {
            GameConfigHolder.TroopDef def = GameConfigHolder.troop(en.getKey());
            if (def != null) cap += def.load * en.getValue();
        }
        Map<String, Long> loot = new LinkedHashMap<>();
        if (cap <= 0) return loot;
        long[] stocks = {city.food, city.stone, city.oil, city.rare, city.gold};
        String[] keys = {"food", "stone", "oil", "rare", "gold"};
        long remaining = cap;
        for (int i = 0; i < keys.length; i++) {
            long share = remaining / (keys.length - i);
            long take = Math.min(Math.max(0, stocks[i]), share);
            if (take > 0) {
                loot.put(keys[i], take);
                remaining -= take;
            }
        }
        return loot;
    }

    /** 城市最高等级建筑降 1 级；市政中心同步 townhall_level。 */
    private void downgradeHighestBuilding(long cityId) {
        List<BuildingMapper.Building> buildings = buildingMapper.findByCity(cityId);
        BuildingMapper.Building best = null;
        for (BuildingMapper.Building b : buildings) {
            if (b.level <= 1) continue;
            if (best == null || b.level > best.level) best = b;
        }
        if (best == null) return;
        int level = best.level - 1;
        int workPop = (int) Math.max(0,
                Math.round(best.workPop * (level / (double) best.level)));
        buildingMapper.downgrade(best.id, level, workPop);
        if (best.buildingType == 1) {
            cityMapper.updateTownhallLevel(cityId, level);
        }
    }

    /**
     * 带队军官经验（07 §5.1）：胜利 100 + 目标等级×20，失败 20；侦查/运输不发。
     */
    private long awardOfficerExp(BattleSnapshot snap, long cityId, boolean win, int targetLevel) {
        if (snap.attackerOfficerId == null) return 0L;
        OfficerMapper.Officer officer = officerMapper.findById(snap.attackerOfficerId);
        if (officer == null) return 0L;
        long exp = win ? 100L + Math.max(1, targetLevel) * 20L : 20L;
        officerService.awardExp(officer, exp, cityId);
        return exp;
    }

    private CityMapper.City defenderCity(TileMapper.Tile tile) {
        if (tile == null) return null;
        if (tile.status == 2) return cityMapper.findByTileId(tile.id);
        if (tile.ownerCityId != null) return cityMapper.findById(tile.ownerCityId);
        return null;
    }

    /** 战报 payload（T26 JSONB）：战场初始化 + 双方面板 + 逐回合演练 + 战损 + 奖励，整体下发 */
    private Map<String, Object> buildPayload(ExpeditionMapper.Expedition e, TileMapper.Tile tile,
                                             BattleSnapshot snap, BattleEngine.Result r,
                                             Map<Integer, Long> survived, Map<String, Long> loot,
                                             Map<String, Integer> drops) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("expeditionId", e.id);
        m.put("actionType", e.type);
        m.put("tileId", tile.id);
        m.put("tileX", tile.x);
        m.put("tileY", tile.y);
        m.put("tileLevel", tile.level);
        m.put("winner", r.winner);
        m.put("totalRounds", r.totalRounds);
        m.put("defenderName", snap.defender.name);
        // 战场初始化信息 + 双方加成后面板（含分解，供复盘弹窗）
        m.put("battlefield", r.battlefield);
        m.put("panels", r.panels);
        // 逐回合演练事件（技能声明在前、动作含移动/攻击/反击/溅射分解、回合结束状态）
        m.put("rounds", r.rounds);
        // 战损报告：进攻方/防守方 兵种 出战 → 剩余
        m.put("lossReport", r.lossReport);
        // 简版统计（兼容列表摘要）
        List<Map<String, Object>> aUnits = new ArrayList<>();
        for (BattleSnapshot.Unit u : snap.attacker.units) {
            aUnits.add(Map.of("type", u.troopType,
                    "name", GameConfigHolder.troop(u.troopType).name,
                    "count", u.count,
                    "loss", r.attackerLossByType.getOrDefault(u.troopType, 0L),
                    "survived", survived.getOrDefault(u.troopType, 0L)));
        }
        m.put("attacker", aUnits);
        List<Map<String, Object>> dUnits = new ArrayList<>();
        for (BattleSnapshot.Unit u : snap.defender.units) {
            dUnits.add(Map.of("type", u.troopType,
                    "name", GameConfigHolder.troop(u.troopType).name,
                    "count", u.count,
                    "loss", r.defenderLossByType.getOrDefault(u.troopType, 0L)));
        }
        m.put("defender", dUnits);
        m.put("loot", loot);
        m.put("drops", drops); // 军官道具掉落栏（07 §5.2：写入战报「统计与明细」）
        return m;
    }
}
