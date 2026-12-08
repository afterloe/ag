package com.ag.scheduler;

import com.ag.application.PowerService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.boot.context.event.ApplicationReadyEvent;
import org.springframework.context.event.EventListener;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

import java.util.Map;

/**
 * 全区排行榜战力快照任务（新增）：每 15 分钟全量重算并 UPSERT 战力快照表。
 * 榜单查询全部走快照；个人实时战力由接口现算，与本任务无关。
 */
@Component
public class PowerRankTask {

    private static final Logger log = LoggerFactory.getLogger(PowerRankTask.class);

    private final PowerService powerService;

    public PowerRankTask(PowerService powerService) {
        this.powerService = powerService;
    }

    @Scheduled(cron = "0 */15 * * * *", zone = "Asia/Shanghai")
    @SchedulerLock(name = "powerRankSnapshot", lockAtMostFor = "PT14M", lockAtLeastFor = "PT1M")
    public void snapshot() {
        Map<String, Object> stat = powerService.snapshotAll();
        log.info("战力榜快照完成 {} 名玩家", stat.get("players"));
    }

    /** 启动补算：新库首次部署/停机重启后先出一份可用榜单。 */
    @EventListener(ApplicationReadyEvent.class)
    public void snapshotOnStartup() {
        Map<String, Object> stat = powerService.snapshotAll();
        log.info("启动战力榜快照 {} 名玩家", stat.get("players"));
    }
}
