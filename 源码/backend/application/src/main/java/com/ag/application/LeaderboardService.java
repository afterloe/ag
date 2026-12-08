package com.ag.application;

import com.ag.common.BizException;
import com.ag.config.GameConfigHolder;
import com.ag.common.ErrorCode;
import com.ag.infra.mapper.PlayerMapper;
import com.ag.infra.mapper.PowerSnapshotMapper;
import org.springframework.stereotype.Service;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * 全区排行榜（新增）读取服务：
 * - 战力榜：快照分页（ORDER BY power DESC），支持全服完整分页；
 * - 官职榜：品级降序，同品级按战力快照降序（官职是资格，战力决序）；
 * - 我的战绩：快照名次 + 实时战力明细（实时值与榜上值允许短暂偏差，见快照刷新周期）。
 */
@Service
public class LeaderboardService {

    private static final int MAX_PAGE_SIZE = 100;

    private final PowerSnapshotMapper powerMapper;
    private final PlayerMapper playerMapper;
    private final PowerService powerService;

    public LeaderboardService(PowerSnapshotMapper powerMapper, PlayerMapper playerMapper,
                              PowerService powerService) {
        this.powerMapper = powerMapper;
        this.playerMapper = playerMapper;
        this.powerService = powerService;
    }

    /** 战力榜分页（page 从 1 起）。 */
    public Map<String, Object> powerPage(long playerId, int page, int size) {
        PlayerMapper.Player me = requirePlayer(playerId);
        int p = normalizePage(page);
        int s = normalizeSize(size);
        List<Map<String, Object>> list = new ArrayList<>();
        for (PowerSnapshotMapper.PowerRow r : powerMapper.powerPage(s, (p - 1) * s)) {
            list.add(powerDto(r, r.playerId == me.id));
        }
        long total = powerMapper.countPlayers();
        PowerSnapshotMapper.RankOfRow mine = powerMapper.rankOfPlayer(playerId);

        Map<String, Object> data = new LinkedHashMap<>();
        data.put("page", p);
        data.put("size", s);
        data.put("total", total);
        data.put("list", list);
        data.put("me", meDto(mine, powerService.live(playerId)));
        return data;
    }

    /** 官职榜分页：品级降序 + 同品级战力降序。 */
    public Map<String, Object> officialPage(long playerId, int page, int size) {
        PlayerMapper.Player me = requirePlayer(playerId);
        int p = normalizePage(page);
        int s = normalizeSize(size);
        List<Map<String, Object>> list = new ArrayList<>();
        for (PowerSnapshotMapper.OfficialRow r : powerMapper.officialPage(s, (p - 1) * s)) {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("rank", r.rankNo);
            m.put("playerId", r.playerId);
            m.put("username", r.username);
            putRace(m, r.raceId);
            m.put("cityCount", r.cityCount);
            m.put("rankCode", r.rankCode);
            m.put("rankName", RankService.rankName(r.rankCode));
            m.put("power", r.power);
            m.put("me", r.playerId == me.id);
            list.add(m);
        }
        long total = powerMapper.countPlayers();

        Map<String, Object> data = new LinkedHashMap<>();
        data.put("page", p);
        data.put("size", s);
        data.put("total", total);
        data.put("list", list);
        Map<String, Object> meInfo = new LinkedHashMap<>();
        Long officialRank = powerMapper.officialRankOf(playerId);
        meInfo.put("rank", officialRank);
        meInfo.put("power", powerMapper.powerOfPlayer(playerId));
        meInfo.put("live", null);
        data.put("me", meInfo);
        return data;
    }

    /** 我的战绩：实时战力明细 + 榜上名次/快照值。 */
    public Map<String, Object> me(long playerId) {
        requirePlayer(playerId);
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("live", powerService.live(playerId));
        PowerSnapshotMapper.RankOfRow mine = powerMapper.rankOfPlayer(playerId);
        if (mine != null) {
            m.put("rank", mine.rankNo);
            m.put("power", mine.power);
        } else {
            m.put("rank", null);
            m.put("power", null);
        }
        return m;
    }

    private Map<String, Object> powerDto(PowerSnapshotMapper.PowerRow r, boolean isMe) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("rank", r.rankNo);
        m.put("playerId", r.playerId);
        m.put("username", r.username);
        putRace(m, r.raceId);
        m.put("cityCount", r.cityCount);
        m.put("power", r.power);
        m.put("army", r.powerArmy);
        m.put("tech", r.powerTech);
        m.put("defense", r.powerDefense);
        m.put("officer", r.powerOfficer);
        m.put("formation", r.powerFormation);
        m.put("me", isMe);
        return m;
    }

    private Map<String, Object> meDto(PowerSnapshotMapper.RankOfRow mine, Map<String, Object> live) {
        Map<String, Object> m = new LinkedHashMap<>();
        if (mine != null) {
            m.put("rank", mine.rankNo);
            m.put("power", mine.power);
        } else {
            m.put("rank", null);
            m.put("power", null);
        }
        m.put("live", live);
        return m;
    }

    private void putRace(Map<String, Object> m, long raceId) {
        GameConfigHolder.RaceDef race = GameConfigHolder.race((int) raceId);
        m.put("raceId", race == null ? 0 : race.id);
        m.put("raceName", race == null ? "未选择" : race.name);
        m.put("raceKey", race == null ? null : race.key);
    }

    private PlayerMapper.Player requirePlayer(long playerId) {
        PlayerMapper.Player p = playerMapper.findById(playerId);
        if (p == null) throw new BizException(ErrorCode.UNAUTHORIZED);
        return p;
    }

    private int normalizePage(int page) {
        return Math.max(1, page);
    }

    private int normalizeSize(int size) {
        return Math.max(1, Math.min(MAX_PAGE_SIZE, size));
    }
}
