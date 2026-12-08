package com.ag.application;

import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.KouMapper;
import com.ag.infra.mapper.TileMapper;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ThreadLocalRandom;

/**
 * 13.1 周三 08:00 据点刷新：
 * 先移除地图上所有现存寇，再对所有无主平原独立判定——
 * 玩家城市 5 格内（切比雪夫距离）80%，5 格外 10%；命中后按该平原等级生成寇。
 */
@Service
public class KouSpawnService {

    private static final Logger log = LoggerFactory.getLogger(KouSpawnService.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final KouMapper kouMapper;
    private final TileMapper tileMapper;
    private final CityMapper cityMapper;
    private final KouRespawnService kouRespawnService;

    public KouSpawnService(KouMapper kouMapper, TileMapper tileMapper,
                           CityMapper cityMapper, KouRespawnService kouRespawnService) {
        this.kouMapper = kouMapper;
        this.tileMapper = tileMapper;
        this.cityMapper = cityMapper;
        this.kouRespawnService = kouRespawnService;
    }

    @Transactional
    public int refreshWeekly() {
        List<CityMapper.City> cities = cityMapper.findAllWithCoords();
        List<TileMapper.Tile> plains = tileMapper.findUnownedPlains();

        // 刷新时刻所有现存寇先整体消失；status=4 的地块恢复为无主后再参与判定。
        kouMapper.deleteAll();
        tileMapper.clearKouTiles();

        ThreadLocalRandom r = ThreadLocalRandom.current();
        OffsetDateTime next = OffsetDateTime.now().plusHours(2);
        int spawned = 0;
        for (TileMapper.Tile tile : plains) {
            boolean near = false;
            for (CityMapper.City city : cities) {
                if (Math.max(Math.abs(tile.x - city.tileX), Math.abs(tile.y - city.tileY)) <= 5) {
                    near = true;
                    break;
                }
            }
            double chance = near ? 0.8 : 0.1;
            if (r.nextDouble() >= chance) continue;

            int level = tile.level;
            boolean coastal = tileMapper.existsSeaNear(tile.x, tile.y, 2);
            Map<String, Object> troops = kouRespawnService.randomTroops(level, coastal);
            Map<String, Object> officer = kouRespawnService.randomOfficer(level);
            int formationId = 1 + r.nextInt(9);
            Map<String, Object> defense = kouRespawnService.randomDefense(level);
            try {
                kouMapper.insert(tile.id, level, next,
                        MAPPER.writeValueAsString(troops),
                        MAPPER.writeValueAsString(officer),
                        formationId,
                        MAPPER.writeValueAsString(defense), coastal);
                tileMapper.markKou(tile.id);
                spawned++;
            } catch (Exception e) {
                throw new IllegalStateException("寇刷新写入失败 tileId=" + tile.id, e);
            }
        }
        log.info("周三寇刷新完成：候选平原 {} 块，生成 {} 个寇", plains.size(), spawned);
        return spawned;
    }
}
