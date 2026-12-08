package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ItemMapper;
import com.ag.infra.mapper.RaceMapper;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 账号级种族：首次选择由市政中心 3→4 触发；存量已过 4 级的账号补选。
 * 改族只能消耗换族令（item id 由 races.json 配置），即时生效，不追溯已有队列/战斗快照。
 */
@Service
public class RaceService {

    private final RaceMapper raceMapper;
    private final CityMapper cityMapper;
    private final ItemMapper itemMapper;

    public RaceService(RaceMapper raceMapper, CityMapper cityMapper, ItemMapper itemMapper) {
        this.raceMapper = raceMapper;
        this.cityMapper = cityMapper;
        this.itemMapper = itemMapper;
    }

    /** 前端顶栏/强制弹窗统一读取：三族资料、是否可选、是否已选择。 */
    public Map<String, Object> view(long playerId) {
        RaceMapper.RaceRow mine = raceMapper.findByPlayer(playerId);
        boolean eligible = isEligible(playerId);
        List<Map<String, Object>> races = new ArrayList<>();
        for (GameConfigHolder.RaceDef r : GameConfigHolder.raceConfig().races) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("id", r.id);
            m.put("key", r.key);
            m.put("name", r.name);
            m.put("color", r.color);
            m.put("desc", r.desc);
            m.put("counters", r.counters);
            m.put("counterName", r.counterName);
            m.put("branch", r.branch);
            m.put("branchName", r.branchName);
            m.put("bonusTexts", r.bonusTexts);
            m.put("selected", mine != null && mine.raceId == r.id);
            races.add(m);
        }
        Map<String, Object> data = new LinkedHashMap<>();
        data.put("races", races);
        data.put("selectedId", mine == null ? null : mine.raceId);
        data.put("eligible", eligible);
        data.put("needChoice", eligible && mine == null);
        data.put("changeItemId", GameConfigHolder.raceConfig().changeItemId);
        data.put("unlockTownhallLevel", GameConfigHolder.raceConfig().unlockTownhallLevel);
        return data;
    }

    /** 首次选择：必须已达到解锁条件，且尚未选择过。 */
    @Transactional
    public Map<String, Object> choose(long playerId, int raceId) {
        GameConfigHolder.RaceDef race = requireRace(raceId);
        if (raceMapper.findByPlayer(playerId) != null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "已选择种族，如需更改请使用换族令");
        }
        if (!isEligible(playerId)) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "市政中心达到 4 级后才可选择种族");
        }
        if (raceMapper.insert(playerId, raceId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "种族选择失败，请重试");
        }
        return view(playerId);
    }

    /** 使用换族令改族：道具由 ItemService 在同一事务内扣减。 */
    @Transactional
    public Map<String, Object> change(long playerId, int raceId) {
        GameConfigHolder.RaceDef race = requireRace(raceId);
        int itemId = GameConfigHolder.raceConfig().changeItemId;
        if (itemMapper.countOf(playerId, itemId) <= 0) {
            throw new BizException(ErrorCode.PARAM_INVALID, "换族令数量不足");
        }
        RaceMapper.RaceRow mine = raceMapper.findByPlayer(playerId);
        if (mine == null) {
            if (raceMapper.insert(playerId, raceId) == 0) {
                throw new BizException(ErrorCode.STATE_CONFLICT, "种族选择失败，请重试");
            }
        } else if (raceMapper.update(playerId, raceId) == 0) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "改族失败，请重试");
        }
        Map<String, Object> result = view(playerId);
        result.put("message", "已改为「" + race.name + "」，进行中的队列与战斗不受影响");
        return result;
    }

    /** 市政中心升 4 前校验；前端会在点击升级时提前弹窗，这里兜底防绕过。 */
    public void requireBeforeTownhall4(long playerId) {
        if (raceMapper.findByPlayer(playerId) == null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "请先选择种族，再将市政中心升到 4 级");
        }
    }

    /** 账号下任意城市达到 4 级（含正在升 4）即视为已解锁。 */
    public boolean isEligible(long playerId) {
        int unlock = GameConfigHolder.raceConfig().unlockTownhallLevel;
        for (CityMapper.City c : cityMapper.findByPlayerId(playerId)) {
            if (c.townhallLevel >= unlock) return true;
            if (c.townhallUpgradingTo != null && c.townhallUpgradingTo >= unlock) return true;
        }
        return false;
    }

    private GameConfigHolder.RaceDef requireRace(int raceId) {
        GameConfigHolder.RaceDef race = GameConfigHolder.race(raceId);
        if (race == null) throw new BizException(ErrorCode.PARAM_INVALID, "未知种族");
        return race;
    }
}
