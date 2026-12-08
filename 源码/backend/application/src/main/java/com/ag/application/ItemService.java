package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.*;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.Duration;
import java.time.OffsetDateTime;
import java.util.*;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 道具使用（7.5 / 40）：宝箱、人口令、迁城令、施工队扩编、队列加速券。
 * 所有效果先校验再消耗；道具归属玩家，城市类效果作用于当前城市。
 */
@Service
public class ItemService {

    public static final int POPULATION_TOKEN = 23;
    public static final int RANDOM_RELOCATE = 24;
    public static final int ADVANCED_RELOCATE = 25;
    public static final int BUILDER_BOOST = 26;
    public static final int SPEED_30 = 27;
    public static final int SPEED_10_MIN = 28;
    public static final int INSTANT_FINISH = 29;
    public static final int SPEED_1_HOUR = 30;
    public static final int SPEED_3_HOUR = 31;
    public static final int SPEED_5_HOUR = 32;
    public static final int COMPLETE_BUILDINGS = 33;
    public static final int RACE_CHANGE = 34;

    private final ItemMapper itemMapper;
    private final CityMapper cityMapper;
    private final TileMapper tileMapper;
    private final BuildingMapper buildingMapper;
    private final ProductionMapper productionMapper;
    private final TechMapper techMapper;
    private final DefenseMapper defenseMapper;
    private final ExpeditionMapper expeditionMapper;
    private final JewelMapper jewelMapper;
    private final ResourceSettleService settleService;
    private final ProductionCalculator calculator;
    private final PlayerMapper playerMapper;
    private final RaceService raceService;

    public ItemService(ItemMapper itemMapper, CityMapper cityMapper, TileMapper tileMapper,
                       BuildingMapper buildingMapper, ProductionMapper productionMapper,
                       TechMapper techMapper, DefenseMapper defenseMapper, ExpeditionMapper expeditionMapper,
                       JewelMapper jewelMapper, ResourceSettleService settleService,
                       ProductionCalculator calculator, PlayerMapper playerMapper, RaceService raceService) {
        this.itemMapper = itemMapper;
        this.cityMapper = cityMapper;
        this.tileMapper = tileMapper;
        this.buildingMapper = buildingMapper;
        this.productionMapper = productionMapper;
        this.techMapper = techMapper;
        this.defenseMapper = defenseMapper;
        this.expeditionMapper = expeditionMapper;
        this.jewelMapper = jewelMapper;
        this.settleService = settleService;
        this.calculator = calculator;
        this.playerMapper = playerMapper;
        this.raceService = raceService;
    }

    /** 当前城所有可加速队列；结束时间转 epoch millis 供前端倒计时。 */
    public List<Map<String, Object>> queues(long playerId, long cityId) {
        CityMapper.City city = owned(playerId, cityId);
        OffsetDateTime now = OffsetDateTime.now();
        List<Map<String, Object>> list = new ArrayList<>();
        for (BuildingMapper.Building b : buildingMapper.findByCity(cityId)) {
            if (b.upgradingTo != null && b.finishAt != null) {
                GameConfigHolder.BuildingDef def = GameConfigHolder.building(b.buildingType);
                list.add(queue("building", b.id, "建筑 · " + def.name + " 升级至 Lv" + b.upgradingTo,
                        b.finishAt, now));
            }
        }
        if (city.townhallUpgradingTo != null && city.townhallFinishAt != null) {
            list.add(queue("townhall", city.id, "市政中心 升级至 Lv" + city.townhallUpgradingTo,
                    city.townhallFinishAt, now));
        }
        for (ProductionMapper.UnitOrder o : productionMapper.findActiveByCity(cityId)) {
            GameConfigHolder.TroopDef troop = GameConfigHolder.troop(o.unitType);
            list.add(queue("production", o.id, "征兵 · " + troop.name + " ×" + o.unitCount,
                    o.finishAt, now));
        }
        for (TechMapper.TechProject p : techMapper.findActiveByCity(cityId)) {
            GameConfigHolder.TechDef tech = GameConfigHolder.tech(p.techId);
            list.add(queue("tech", p.id, "科技 · " + tech.name + " 升 " + p.targetLevel + " 级",
                    p.finishAt, now));
        }
        for (DefenseMapper.DefenseOrder o : defenseMapper.listOrders(cityId)) {
            GameConfigHolder.DefenseDef def = GameConfigHolder.defense(o.weapon);
            list.add(queue("defense", o.id, "城防 · " + def.name + " ×" + o.count,
                    o.finishAt, now));
        }
        for (ExpeditionMapper.Expedition e : expeditionMapper.findActiveByCity(cityId)) {
            String status = e.status;
            if ("MOVING".equals(status) && e.arriveAt != null) {
                list.add(queue("expedition", e.id, "出征 · " + expeditionLabel(e.type) + " 去程",
                        e.arriveAt, now));
            } else if (("RETURNING".equals(status) || "RETREATING".equals(status)) && e.returnAt != null) {
                list.add(queue("expedition", e.id, "出征 · " + expeditionLabel(e.type) + " 返程",
                        e.returnAt, now));
            }
        }
        list.sort(Comparator.comparingLong(m -> ((Number) m.get("finishAt")).longValue()));
        return list;
    }

    private Map<String, Object> queue(String type, long id, String label, OffsetDateTime finishAt,
                                      OffsetDateTime now) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("targetType", type);
        m.put("targetId", id);
        m.put("label", label);
        m.put("finishAt", finishAt.toInstant().toEpochMilli());
        m.put("remainingSec", Math.max(0, Duration.between(now, finishAt).getSeconds()));
        return m;
    }

    private static String expeditionLabel(int type) {
        return switch (type) {
            case 1 -> "侦查";
            case 2 -> "掠夺";
            case 3 -> "征服";
            case 4 -> "派遣";
            case 5 -> "运输";
            case 6 -> "采集";
            case 7 -> "调动";
            case 8 -> "资源运输";
            default -> "行动";
        };
    }

    @Transactional
    public Map<String, Object> use(long playerId, long cityId, int itemType, Map<String, Object> body) {
        if (itemMapper.countOf(playerId, itemType) <= 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "道具数量不足");
        }
        GameConfigHolder.ItemDef def = GameConfigHolder.item(itemType);
        if (def == null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "道具不存在");
        }
        CityMapper.City city = settleService.settleAndLoad(cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN, "城市不属于当前玩家");
        }
        Map<String, Object> result;
        if (itemType >= 8 && itemType <= 20) {
            result = openBox(playerId, city, itemType, body);
        } else if (itemType == POPULATION_TOKEN) {
            result = fillPopulation(city);
        } else if (itemType == RANDOM_RELOCATE) {
            result = relocate(city, true, 0, 0);
        } else if (itemType == ADVANCED_RELOCATE) {
            int x = intArg(body, "x", -1);
            int y = intArg(body, "y", -1);
            if (x < 0 || y < 0) {
                throw new BizException(ErrorCode.PARAM_INVALID, "请输入迁城坐标");
            }
            result = relocate(city, false, x, y);
        } else if (itemType == BUILDER_BOOST) {
            result = builderBoost(playerId, city);
        } else if (itemType == COMPLETE_BUILDINGS) {
            result = completeConstruction(city);
        } else if (itemType == RACE_CHANGE) {
            Object raw = body.get("raceId");
            if (!(raw instanceof Number)) {
                throw new BizException(ErrorCode.PARAM_INVALID, "请选择要更换的种族");
            }
            result = raceService.change(playerId, ((Number) raw).intValue());
        } else if (itemType == SPEED_30 || itemType == SPEED_10_MIN || itemType == INSTANT_FINISH
                || itemType == SPEED_1_HOUR || itemType == SPEED_3_HOUR || itemType == SPEED_5_HOUR) {
            result = accelerate(playerId, city, itemType, body);
        } else {
            throw new BizException(ErrorCode.PARAM_INVALID, "该道具请在军官/阵法界面使用");
        }
        if (itemMapper.consume(playerId, itemType) == 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "道具数量不足");
        }
        result.put("itemName", def.name);
        result.put("remaining", itemMapper.countOf(playerId, itemType));
        return result;
    }

    private Map<String, Object> openBox(long playerId, CityMapper.City city, int itemType,
                                       Map<String, Object> body) {
        Map<String, Object> res = new LinkedHashMap<>();
        String msg;
        switch (itemType) {
            case 8, 9, 10 -> {
                long add = itemType == 8 ? 30_000 : itemType == 9 ? 80_000 : 200_000;
                addResources(city, add, add, add, add, 0);
                msg = "四类资源各 +" + add;
            }
            case 11, 12, 13 -> {
                long add = itemType == 11 ? 30_000 : itemType == 12 ? 80_000 : 200_000;
                addResources(city, 0, 0, 0, 0, add);
                msg = "黄金 +" + add;
            }
            case 14 -> {
                String resType = String.valueOf(body.getOrDefault("resourceType", ""));
                long add = 50_000;
                switch (resType) {
                    case "food" -> addResources(city, add, 0, 0, 0, 0);
                    case "stone" -> addResources(city, 0, add, 0, 0, 0);
                    case "oil" -> addResources(city, 0, 0, add, 0, 0);
                    case "rare" -> addResources(city, 0, 0, 0, add, 0);
                    default -> throw new BizException(ErrorCode.PARAM_INVALID, "请选择粮/矿/油/稀之一");
                }
                msg = "指定资源 +" + add;
            }
            case 15, 16, 17 -> {
                int count = itemType == 15 ? 1 : itemType == 16 ? 3 : 5;
                int jewel = ThreadLocalRandom.current().nextInt(1, 6);
                jewelMapper.grant(playerId, jewel, count);
                msg = GameConfigHolder.jewel(jewel).name + " ×" + count;
            }
            case 18, 19, 20 -> {
                int jewel = intArg(body, "jewelType", 0);
                if (jewel < 1 || jewel > 5) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "请选择珠宝类别（1~5）");
                }
                int count = itemType == 18 ? 1 : itemType == 19 ? 3 : 5;
                jewelMapper.grant(playerId, jewel, count);
                msg = GameConfigHolder.jewel(jewel).name + " ×" + count;
            }
            default -> throw new BizException(ErrorCode.PARAM_INVALID, "未知宝箱");
        }
        res.put("message", msg);
        return res;
    }

    private void addResources(CityMapper.City city, long food, long stone, long oil, long rare, long gold) {
        cityMapper.updateResources(city.id, city.food + food, city.stone + stone,
                city.oil + oil, city.rare + rare, city.gold + gold);
    }

    private Map<String, Object> fillPopulation(CityMapper.City city) {
        List<BuildingMapper.Building> buildings = buildingMapper.findByCity(city.id);
        ProductionCalculator.Production prod = calculator.compute(city, buildings);
        long population = Math.max(prod.popCap, prod.workingPop);
        long idle = Math.max(0, population - prod.workingPop);
        cityMapper.updatePops(city.id, population, prod.workingPop, idle);
        return new LinkedHashMap<>(Map.of("message", "人口已补满至 " + population + "，空闲 " + idle,
                "population", population, "idlePop", idle));
    }

    private Map<String, Object> completeConstruction(CityMapper.City city) {
        OffsetDateTime now = OffsetDateTime.now();
        boolean townhall = city.townhallUpgradingTo != null;
        int buildings = buildingMapper.finishAllUpgradesNow(city.id, now);
        if (buildings == 0 && !townhall) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "当前没有正在施工的建筑或市政中心升级");
        }
        if (townhall) {
            cityMapper.accelerateTownhall(city.id, now);
        }
        // 走正常完工链路，保留升级完成后的资源/人口结算与等级写入。
        CityMapper.City done = settleService.settleAndLoad(city.id);
        String msg = "施工队完工令：已完成 " + buildings + " 座建筑";
        if (townhall) msg += "，市政中心已升级至 Lv" + done.townhallLevel;
        return new LinkedHashMap<>(Map.of(
                "message", msg,
                "buildings", buildings,
                "townhall", townhall,
                "townhallLevel", done.townhallLevel));
    }

    private Map<String, Object> builderBoost(long playerId, CityMapper.City city) {
        OffsetDateTime current = playerMapper.builderBoostUntil(playerId);
        OffsetDateTime base = current != null && current.isAfter(OffsetDateTime.now())
                ? current : OffsetDateTime.now();
        OffsetDateTime until = base.plusHours(72);
        playerMapper.setBuilderBoost(playerId, until);
        return new LinkedHashMap<>(Map.of(
                "message", "所有城市施工队上限提升到 10，持续到 " + until,
                "until", until.toInstant().toEpochMilli(),
                "total", 10));
    }

    private Map<String, Object> relocate(CityMapper.City city, boolean random, int x, int y) {
        if (tileMapper.countOwnedByCity(city.id) > 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "请先放弃当前城市的全部野地，再使用迁城道具");
        }
        TileMapper.Tile target = random
                ? tileMapper.findRandomRelocationTarget()
                : tileMapper.findNearestRelocationTarget(x, y);
        if (target == null) {
            throw new BizException(ErrorCode.STATE_CONFLICT,
                    random ? "找不到符合离海 5 格条件的无主平原" : "找不到可迁入的无主平原");
        }
        OffsetDateTime now = OffsetDateTime.now();
        tileMapper.updateStatus(city.tileId, 1, null, null);
        tileMapper.updateStatus(target.id, 2, null, now);
        cityMapper.relocateTile(city.id, target.id);
        return new LinkedHashMap<>(Map.of("message", "城市已迁至 (" + target.x + ", " + target.y + ")",
                "x", target.x, "y", target.y, "tileId", target.id));
    }

    private Map<String, Object> accelerate(long playerId, CityMapper.City city, int itemType,
                                            Map<String, Object> body) {
        String targetType = String.valueOf(body.getOrDefault("targetType", ""));
        long targetId = longArg(body, "targetId", -1);
        if (targetId < 0 || targetType.isBlank()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "请选择要加速的队列");
        }
        OffsetDateTime now = OffsetDateTime.now();
        OffsetDateTime finishAt = switch (targetType) {
            case "building" -> {
                BuildingMapper.Building b = buildingMapper.findById(targetId);
                if (b == null || b.cityId != city.id || b.upgradingTo == null) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "建筑升级队列不存在");
                }
                yield b.finishAt;
            }
            case "townhall" -> {
                if (city.townhallUpgradingTo == null) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "市政中心升级队列不存在");
                }
                yield city.townhallFinishAt;
            }
            case "production" -> {
                ProductionMapper.UnitOrder o = productionMapper.findById(targetId);
                if (o == null || o.cityId != city.id || o.status != 1) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "征兵队列不存在");
                }
                yield o.finishAt;
            }
            case "tech" -> {
                TechMapper.TechProject p = techMapper.findActiveByCity(city.id).stream()
                        .filter(x -> x.id != null && x.id == targetId).findFirst()
                        .orElseThrow(() -> new BizException(ErrorCode.PARAM_INVALID, "科技队列不存在"));
                yield p.finishAt;
            }
            case "defense" -> {
                DefenseMapper.DefenseOrder o = defenseMapper.findOrder(targetId);
                if (o == null || o.cityId != city.id || o.status != 1) {
                    throw new BizException(ErrorCode.PARAM_INVALID, "城防队列不存在");
                }
                yield o.finishAt;
            }
            case "expedition" -> {
                ExpeditionMapper.Expedition e = expeditionMapper.findActiveByCity(city.id).stream()
                        .filter(x -> x.id == targetId).findFirst()
                        .orElseThrow(() -> new BizException(ErrorCode.PARAM_INVALID, "出征队列不存在"));
                if ("MOVING".equals(e.status)) yield e.arriveAt;
                if ("RETURNING".equals(e.status) || "RETREATING".equals(e.status)) yield e.returnAt;
                throw new BizException(ErrorCode.PARAM_INVALID, "该出征当前不在行军队列");
            }
            default -> throw new BizException(ErrorCode.PARAM_INVALID, "未知队列类型");
        };
        if (finishAt == null) {
            throw new BizException(ErrorCode.PARAM_INVALID, "该队列没有可加速的完成时间");
        }
        long remainingMs = Math.max(0, Duration.between(now, finishAt).toMillis());
        long reduceMs = switch (itemType) {
            case SPEED_30 -> Math.round(remainingMs * 0.30);
            case SPEED_10_MIN -> Math.min(Duration.ofMinutes(10).toMillis(), remainingMs);
            case SPEED_1_HOUR -> Math.min(Duration.ofHours(1).toMillis(), remainingMs);
            case SPEED_3_HOUR -> Math.min(Duration.ofHours(3).toMillis(), remainingMs);
            case SPEED_5_HOUR -> Math.min(Duration.ofHours(5).toMillis(), remainingMs);
            default -> remainingMs;
        };
        OffsetDateTime newFinish = finishAt.minus(Duration.ofMillis(reduceMs));
        if (newFinish.isBefore(now)) newFinish = now;
        int affected = switch (targetType) {
            case "building" -> buildingMapper.accelerateUpgrade(targetId, newFinish);
            case "townhall" -> cityMapper.accelerateTownhall(city.id, newFinish);
            case "production" -> productionMapper.accelerateOrder(targetId, newFinish);
            case "tech" -> techMapper.accelerateProject(targetId, newFinish);
            case "defense" -> defenseMapper.accelerateOrder(targetId, newFinish);
            case "expedition" -> {
                ExpeditionMapper.Expedition e = expeditionMapper.findById(targetId);
                yield "MOVING".equals(e.status)
                        ? expeditionMapper.accelerateArrival(targetId, newFinish)
                        : expeditionMapper.accelerateReturn(targetId, newFinish);
            }
            default -> 0;
        };
        if (affected == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "队列已结束或无法加速");
        }
        long reducedSec = Math.max(0, Duration.between(newFinish, finishAt).getSeconds());
        return new LinkedHashMap<>(Map.of("message", "已缩短 " + reducedSec + " 秒",
                "finishAt", newFinish.toInstant().toEpochMilli(), "reducedSec", reducedSec));
    }

    private CityMapper.City owned(long playerId, long cityId) {
        CityMapper.City city = cityMapper.findById(cityId);
        if (city == null || city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN, "城市不属于当前玩家");
        }
        return city;
    }

    private static int intArg(Map<String, Object> body, String key, int def) {
        Object v = body.get(key);
        if (v instanceof Number n) return n.intValue();
        if (v instanceof String s && !s.isBlank()) {
            try { return Integer.parseInt(s.trim()); } catch (NumberFormatException ignored) { }
        }
        return def;
    }

    private static long longArg(Map<String, Object> body, String key, long def) {
        Object v = body.get(key);
        if (v instanceof Number n) return n.longValue();
        if (v instanceof String s && !s.isBlank()) {
            try { return Long.parseLong(s.trim()); } catch (NumberFormatException ignored) { }
        }
        return def;
    }
}
