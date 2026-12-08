package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.BuildingMapper;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.JewelMapper;
import com.ag.infra.mapper.TradeMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 资源交易中心（设计文档第四章 1）：
 * 系统市场、挂单即支付、配送线 = 建筑等级、随机 30~1000 秒送达、5% 手续费。
 * 当前实现服务四类资源买入/卖出 + 珠宝卖出，订单共用挂单槽。
 */
@Service
public class TradeService {

    private static final int TRADE_BUILDING = 15;
    private static final int MIN_RESOURCE_QTY = 1000;
    private static final int MAX_RESOURCE_QTY = 10000;
    private static final int MAX_JEWEL_QTY = 10;
    private static final int FEE_PERCENT = 95; // 珠宝卖出手续费
    private static final int BUY_MARKUP_PERCENT = 115; // 资源买入价上浮 15%
    private static final int SELL_RATE_PERCENT = 85;  // 资源卖出到手 85%

    private static final Map<Integer, String> RES_NAMES = Map.of(1, "粮食", 2, "矿产", 3, "石油", 4, "稀土");
    private static final Map<Integer, String> RES_ICONS = Map.of(1, "🌾", 2, "⛏️", 3, "🛢️", 4, "💎");
    private static final Map<Integer, Integer> PRICES = Map.of(1, 40, 2, 60, 3, 100, 4, 160);

    private final TradeMapper tradeMapper;
    private final CityMapper cityMapper;
    private final BuildingMapper buildingMapper;
    private final JewelMapper jewelMapper;
    private final CityService cityService;

    public TradeService(TradeMapper tradeMapper, CityMapper cityMapper, BuildingMapper buildingMapper,
                        JewelMapper jewelMapper, CityService cityService) {
        this.tradeMapper = tradeMapper;
        this.cityMapper = cityMapper;
        this.buildingMapper = buildingMapper;
        this.jewelMapper = jewelMapper;
        this.cityService = cityService;
    }

    /** 交易中心面板：资源/珠宝库存、系统价、挂单槽、配送线与订单。 */
    @Transactional
    public Map<String, Object> view(long playerId, long cityId) {
        cityService.loadOwned(playerId, cityId);
        settleCity(cityId);
        CityMapper.City city = cityMapper.findById(cityId);
        int level = buildingMapper.maxLevelByType(cityId, TRADE_BUILDING);
        List<TradeMapper.TradeOrder> orders = tradeMapper.findActiveByCity(cityId);

        Map<String, Object> m = new LinkedHashMap<>();
        m.put("level", level);
        m.put("slots", level);
        m.put("used", orders.size());
        m.put("deliveryLines", level);
        m.put("unlimitedDelivery", true);
        m.put("delivering", tradeMapper.countDelivering(cityId));
        m.put("gold", city.gold);
        m.put("food", city.food);
        m.put("stone", city.stone);
        m.put("oil", city.oil);
        m.put("rare", city.rare);

        List<Map<String, Object>> resources = new ArrayList<>();
        int[] ids = {1, 2, 3, 4};
        for (int id : ids) {
            resources.add(resourceView(id, amount(city, id)));
        }
        m.put("resources", resources);

        List<Map<String, Object>> jewels = new ArrayList<>();
        for (JewelMapper.PlayerJewel row : jewelMapper.findByPlayer(playerId)) {
            GameConfigHolder.JewelDef def = GameConfigHolder.jewel(row.jewelType);
            Map<String, Object> j = new LinkedHashMap<>();
            j.put("type", def.id);
            j.put("name", def.name);
            j.put("icon", def.icon);
            j.put("count", row.count);
            j.put("price", def.price);
            j.put("netPrice", def.price * FEE_PERCENT / 100);
            jewels.add(j);
        }
        m.put("jewels", jewels);
        m.put("orders", orders.stream().map(this::orderView).toList());
        m.put("now", System.currentTimeMillis());
        return m;
    }

    /** 下单：资源买/卖或珠宝卖。挂单即扣资源/黄金/珠宝；配送线有空则立即进入配送。 */
    @Transactional
    public Map<String, Object> create(long playerId, long cityId, Map<String, Object> body) {
        cityService.loadOwned(playerId, cityId);
        settleCity(cityId);
        int level = buildingMapper.maxLevelByType(cityId, TRADE_BUILDING);
        if (level < 1) throw new BizException(ErrorCode.STATE_CONFLICT, "资源交易中心尚未建造");

        CityMapper.City city = cityMapper.lockById(cityId);
        int active = tradeMapper.countActive(cityId);
        if (active >= level) {
            throw new BizException(ErrorCode.SLOT_OCCUPIED,
                    "挂单槽已满（" + active + "/" + level + "），等待订单送达或撤单");
        }

        String side = str(body.get("side")).toUpperCase();
        long quantity = number(body.get("quantity"));
        String orderType;
        Integer resourceType = null;
        Integer jewelType = null;
        long goldAmount;

        if ("BUY".equals(side) || "RESOURCE_BUY".equals(side)) {
            resourceType = resourceType(str(body.get("resource")));
            validateResourceQty(quantity);
            orderType = "RESOURCE_BUY";
            long cost = (long) PRICES.get(resourceType) * quantity * BUY_MARKUP_PERCENT / 100_000;
            if (city.gold < cost) throw new BizException(ErrorCode.RESOURCE_SHORTAGE,
                    "黄金不足，买入需要 " + cost);
            city.gold -= cost;
            goldAmount = cost;
            cityMapper.updateResources(city.id, city.food, city.stone, city.oil, city.rare, city.gold);
        } else if ("SELL".equals(side) || "RESOURCE_SELL".equals(side)) {
            resourceType = resourceType(str(body.get("resource")));
            validateResourceQty(quantity);
            if (amount(city, resourceType) < quantity) {
                throw new BizException(ErrorCode.RESOURCE_SHORTAGE, RES_NAMES.get(resourceType) + "不足");
            }
            orderType = "RESOURCE_SELL";
            long gross = (long) PRICES.get(resourceType) * quantity / 1000;
            goldAmount = gross * SELL_RATE_PERCENT / 100;
            setAmount(city, resourceType, amount(city, resourceType) - quantity);
            cityMapper.updateResources(city.id, city.food, city.stone, city.oil, city.rare, city.gold);
        } else if ("JEWEL_SELL".equals(side) || "JEWEL".equals(side)) {
            jewelType = (int) number(body.get("jewelType"));
            if (jewelType < 1 || jewelType > 5) throw new BizException(ErrorCode.PARAM_INVALID, "未知珠宝类型");
            if (quantity < 1 || quantity > MAX_JEWEL_QTY) throw new BizException(ErrorCode.PARAM_AMOUNT_INVALID,
                    "珠宝单笔数量为 1~" + MAX_JEWEL_QTY + " 颗");
            GameConfigHolder.JewelDef jewel = GameConfigHolder.jewel(jewelType);
            if (jewel == null) throw new BizException(ErrorCode.PARAM_INVALID, "未知珠宝类型");
            if (jewelMapper.consume(playerId, jewelType, (int) quantity) == 0) {
                throw new BizException(ErrorCode.RESOURCE_SHORTAGE, "珠宝数量不足");
            }
            orderType = "JEWEL_SELL";
            long gross = (long) jewel.price * quantity;
            goldAmount = gross * FEE_PERCENT / 100;
        } else {
            throw new BizException(ErrorCode.PARAM_INVALID, "未知交易类型");
        }

        OffsetDateTime now = OffsetDateTime.now();
        int delivering = tradeMapper.countDelivering(cityId);
        boolean startNow = true; // 等级只限制挂单卡槽；配送线不再受等级限制
        TradeMapper.TradeOrder order = new TradeMapper.TradeOrder();
        order.cityId = cityId;
        order.orderType = orderType;
        order.resourceType = resourceType;
        order.jewelType = jewelType;
        order.quantity = quantity;
        order.goldAmount = goldAmount;
        order.status = startNow ? "DELIVERING" : "QUEUED";
        order.deliverAt = startNow ? now.plusSeconds(ThreadLocalRandom.current().nextInt(30, 1001)) : null;
        tradeMapper.insert(order);
        return view(playerId, cityId);
    }

    /** 撤单：只有排队中可撤，按原支付全额返还。 */
    @Transactional
    public Map<String, Object> cancel(long playerId, long orderId) {
        TradeMapper.TradeOrder order = tradeMapper.lockById(orderId);
        if (order == null) throw new BizException(ErrorCode.PARAM_INVALID, "订单不存在");
        CityMapper.City city = cityService.loadOwned(playerId, order.cityId);
        city = cityMapper.lockById(city.id);
        if (!"QUEUED".equals(order.status)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "订单已进入配送，不能撤单");
        }
        if (tradeMapper.cancel(order.id, OffsetDateTime.now()) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "订单状态已变化，不能撤单");
        }
        refund(city, order);
        cityMapper.updateResources(city.id, city.food, city.stone, city.oil, city.rare, city.gold);
        return view(playerId, order.cityId);
    }

    /** 调度：完成到点订单、处理 24h 未排队的撤单、把排队订单分配到空闲配送线。 */
    @Transactional
    public void settleCity(long cityId) {
        int level = buildingMapper.maxLevelByType(cityId, TRADE_BUILDING);
        if (level < 1) return;
        CityMapper.City city = cityMapper.lockById(cityId);
        OffsetDateTime now = OffsetDateTime.now();
        boolean changed = false;

        for (TradeMapper.TradeOrder order : tradeMapper.findDue(cityId, now, 100)) {
            if (tradeMapper.finish(order.id, now) == 0) continue;
            credit(city, order);
            changed = true;
        }
        for (TradeMapper.TradeOrder order : tradeMapper.findExpiredQueued(cityId, now.minusHours(24), 100)) {
            if (tradeMapper.cancel(order.id, now) == 0) continue;
            refund(city, order);
            changed = true;
        }
        if (changed) {
            cityMapper.updateResources(city.id, city.food, city.stone, city.oil, city.rare, city.gold);
        }

        // 完成/撤单释放配送线后，按队列顺序补位。
        while (tradeMapper.countDelivering(cityId) < level) {
            TradeMapper.TradeOrder next = tradeMapper.findNextQueued(cityId);
            if (next == null) break;
            OffsetDateTime deliverAt = now.plusSeconds(ThreadLocalRandom.current().nextInt(30, 1001));
            if (tradeMapper.startDelivery(next.id, deliverAt) == 0) break;
            cityMapper.updateResources(city.id, city.food, city.stone, city.oil, city.rare, city.gold);
        }
    }

    public int settleAll() {
        int n = 0;
        for (Long cityId : tradeMapper.findActiveCityIds()) {
            settleCity(cityId);
            n++;
        }
        return n;
    }

    private void credit(CityMapper.City city, TradeMapper.TradeOrder o) {
        if ("RESOURCE_BUY".equals(o.orderType) && o.resourceType != null) {
            setAmount(city, o.resourceType, amount(city, o.resourceType) + o.quantity);
        } else {
            city.gold += o.goldAmount;
        }
    }

    private void refund(CityMapper.City city, TradeMapper.TradeOrder o) {
        if ("RESOURCE_BUY".equals(o.orderType)) {
            city.gold += o.goldAmount;
        } else if ("RESOURCE_SELL".equals(o.orderType) && o.resourceType != null) {
            setAmount(city, o.resourceType, amount(city, o.resourceType) + o.quantity);
        } else if ("JEWEL_SELL".equals(o.orderType) && o.jewelType != null) {
            jewelMapper.grant(city.playerId, o.jewelType, (int) o.quantity);
        }
    }

    private Map<String, Object> orderView(TradeMapper.TradeOrder o) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", o.id);
        m.put("orderType", o.orderType);
        m.put("resourceType", o.resourceType);
        m.put("jewelType", o.jewelType);
        m.put("quantity", o.quantity);
        m.put("goldAmount", o.goldAmount);
        m.put("status", o.status);
        m.put("createdAt", o.createdAt == null ? null : o.createdAt.toInstant().toEpochMilli());
        m.put("deliverAt", o.deliverAt == null ? null : o.deliverAt.toInstant().toEpochMilli());
        if (o.resourceType != null) {
            m.put("name", RES_NAMES.get(o.resourceType));
            m.put("icon", RES_ICONS.get(o.resourceType));
        } else if (o.jewelType != null) {
            GameConfigHolder.JewelDef def = GameConfigHolder.jewel(o.jewelType);
            m.put("name", def.name);
            m.put("icon", def.icon);
        }
        return m;
    }

    private Map<String, Object> resourceView(int type, long amount) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("type", type);
        m.put("name", RES_NAMES.get(type));
        m.put("icon", RES_ICONS.get(type));
        m.put("amount", amount);
        m.put("price", PRICES.get(type));
        m.put("buyPrice", PRICES.get(type) * BUY_MARKUP_PERCENT / 100);
        m.put("sellPrice", PRICES.get(type) * SELL_RATE_PERCENT / 100);
        m.put("netPrice", PRICES.get(type) * SELL_RATE_PERCENT / 100);
        return m;
    }

    private int resourceType(String name) {
        return switch (name) {
            case "food" -> 1;
            case "stone" -> 2;
            case "oil" -> 3;
            case "rare" -> 4;
            default -> throw new BizException(ErrorCode.PARAM_INVALID, "未知资源：" + name);
        };
    }

    private long amount(CityMapper.City c, int type) {
        return switch (type) {
            case 1 -> c.food;
            case 2 -> c.stone;
            case 3 -> c.oil;
            case 4 -> c.rare;
            default -> 0;
        };
    }

    private void setAmount(CityMapper.City c, int type, long value) {
        switch (type) {
            case 1 -> c.food = value;
            case 2 -> c.stone = value;
            case 3 -> c.oil = value;
            case 4 -> c.rare = value;
            default -> { }
        }
    }

    private void validateResourceQty(long qty) {
        if (qty < 1) {
            throw new BizException(ErrorCode.PARAM_AMOUNT_INVALID, "资源数量必须大于 0");
        }
    }

    private String str(Object o) {
        return o == null ? "" : String.valueOf(o);
    }

    private long number(Object o) {
        if (o instanceof Number n) return n.longValue();
        try { return Long.parseLong(String.valueOf(o)); }
        catch (Exception e) { throw new BizException(ErrorCode.PARAM_INVALID, "数量格式错误"); }
    }
}
