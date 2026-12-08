package com.ag.application;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.RaceMapper;
import org.springframework.stereotype.Service;

/**
 * 种族加成统一读取口：非战斗系统（建筑/科技/生产/出征）只依赖本类。
 * 种族是账号级，未选择时所有系数返回 1.0 / 0。
 */
@Service
public class RaceBonusService {

    private final RaceMapper raceMapper;

    public RaceBonusService(RaceMapper raceMapper) {
        this.raceMapper = raceMapper;
    }

    /** 当前玩家种族定义；未选择返回 null。 */
    public GameConfigHolder.RaceDef of(long playerId) {
        RaceMapper.RaceRow row = raceMapper.findByPlayer(playerId);
        return row == null ? null : GameConfigHolder.race(row.raceId);
    }

    public Integer raceIdOf(long playerId) {
        RaceMapper.RaceRow row = raceMapper.findByPlayer(playerId);
        return row == null ? null : row.raceId;
    }

    public double buildCostMult(long playerId) {
        GameConfigHolder.RaceDef r = of(playerId);
        return r == null ? 1.0 : r.buildCostMult;
    }

    public double techCostMult(long playerId) {
        GameConfigHolder.RaceDef r = of(playerId);
        return r == null ? 1.0 : r.techCostMult;
    }

    public double techSpeedMult(long playerId) {
        GameConfigHolder.RaceDef r = of(playerId);
        return r == null ? 1.0 : r.techSpeedMult;
    }

    public double productionMult(long playerId) {
        GameConfigHolder.RaceDef r = of(playerId);
        return r == null ? 1.0 : r.productionMult;
    }

    public double marchUnitCapMult(long playerId) {
        GameConfigHolder.RaceDef r = of(playerId);
        return r == null ? 1.0 : r.marchUnitCapMult;
    }

    public double marchOilMult(long playerId) {
        GameConfigHolder.RaceDef r = of(playerId);
        return r == null ? 1.0 : r.marchOilMult;
    }
}
