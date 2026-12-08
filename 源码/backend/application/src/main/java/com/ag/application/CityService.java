package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.infra.mapper.CityMapper;
import org.springframework.stereotype.Service;

import java.util.List;

/** 城市查询与多城上下文切换（US-1-4）：所有操作归属由"当前城市上下文"决定（12.5）。 */
@Service
public class CityService {

    private final CityMapper cityMapper;
    private final ResourceSettleService settleService;

    public CityService(CityMapper cityMapper, ResourceSettleService settleService) {
        this.cityMapper = cityMapper;
        this.settleService = settleService;
    }

    /** 先惰性结算再返回（TC-RES-001：一次性补齐 N 小时产出） */
    public List<CityMapper.City> listByPlayer(long playerId) {
        List<CityMapper.City> cities = cityMapper.findByPlayerId(playerId);
        for (CityMapper.City c : cities) {
            CityMapper.City settled = settleService.settleAndLoad(c.id);
            c.food = settled.food;
            c.stone = settled.stone;
            c.oil = settled.oil;
            c.rare = settled.rare;
            c.gold = settled.gold;
        }
        return cities;
    }

    public CityMapper.City loadOwned(long playerId, long cityId) {
        CityMapper.City city = settleService.settleAndLoad(cityId);
        if (city.playerId != playerId) {
            throw new BizException(ErrorCode.FORBIDDEN);
        }
        return city;
    }

    /** 税率调节，即时生效（05-市政中心 §一：档位 0/5/10/15/20/25） */
    public CityMapper.City setTax(long playerId, long cityId, int taxRate) {
        CityMapper.City city = loadOwned(playerId, cityId);
        if (taxRate < 0 || taxRate > 25 || taxRate % 5 != 0) {
            throw new BizException(ErrorCode.PARAM_AMOUNT_INVALID, "税率档位为 0/5/10/15/20/25");
        }
        cityMapper.setTaxRate(cityId, taxRate);
        city.taxRate = taxRate;
        return city;
    }
}
