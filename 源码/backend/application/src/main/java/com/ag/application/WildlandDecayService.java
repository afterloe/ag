package com.ag.application;

import com.ag.infra.mapper.TileMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.List;

/**
 * 有主野地分级掉级（01-世界系统 §10.2）。
 * L8~L10 每 36 小时降 1 级，L5~L7 每 48 小时，L2~L4 每 72 小时，最低 Lv1；
 * 掉级后加成由 WildlandBonus 按新等级实时计算。next_decay_at 在征服时写入，放弃/建城/寇时清空。
 */
@Service
public class WildlandDecayService {

    private static final Logger log = LoggerFactory.getLogger(WildlandDecayService.class);

    private final TileMapper tileMapper;

    public WildlandDecayService(TileMapper tileMapper) {
        this.tileMapper = tileMapper;
    }

    /** 该等级作为当前等级时的掉级间隔。 */
    public static int decayHours(int level) {
        if (level >= 8) return 36;
        if (level >= 5) return 48;
        return 72;
    }

    @Transactional
    public int decayDue(int limit) {
        OffsetDateTime now = OffsetDateTime.now();
        List<TileMapper.Tile> due = tileMapper.findDueDecay(now, limit);
        int done = 0;
        for (TileMapper.Tile tile : due) {
            int oldLevel = tile.level;
            int newLevel = tile.level;
            OffsetDateTime cursor = tile.nextDecayAt;
            // 逐级结算，每级按“降级后的等级”计算下一次间隔，兼容长时间未扫描的积压。
            while (newLevel > 1 && !cursor.isAfter(now)) {
                newLevel--;
                if (newLevel > 1) cursor = cursor.plusHours(decayHours(newLevel));
            }
            if (newLevel <= 1) {
                tileMapper.setLevelOne(tile.id);
            } else {
                tileMapper.decayLevel(tile.id, newLevel, cursor);
            }
            done++;
            log.info("野地掉级 tileId={} Lv{} -> Lv{}", tile.id, oldLevel, newLevel);
        }
        return done;
    }
}
