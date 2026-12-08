package com.ag.scheduler;

import com.ag.application.KouSpawnService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/** 13.1：每周三 08:00（服务端 UTC）统一重建地图上的寇。 */
@Component
public class KouWeeklyTask {

    private static final Logger log = LoggerFactory.getLogger(KouWeeklyTask.class);

    private final KouSpawnService kouSpawnService;

    public KouWeeklyTask(KouSpawnService kouSpawnService) {
        this.kouSpawnService = kouSpawnService;
    }

    @Scheduled(cron = "0 0 8 * * WED", zone = "UTC")
    @SchedulerLock(name = "kouWeeklySpawn", lockAtMostFor = "PT10M", lockAtLeastFor = "PT1M")
    public void refreshWeekly() {
        int spawned = kouSpawnService.refreshWeekly();
        log.info("寇周刷新任务完成，生成 {} 个", spawned);
    }
}
