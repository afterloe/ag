package com.ag.scheduler;

import com.ag.application.OfficerService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/** 军校每日 03:00（北京时间）强制刷新推荐位，不消耗玩家手动刷新次数。 */
@Component
public class AcademyDailyTask {

    private static final Logger log = LoggerFactory.getLogger(AcademyDailyTask.class);

    private final OfficerService officerService;

    public AcademyDailyTask(OfficerService officerService) {
        this.officerService = officerService;
    }

    @Scheduled(cron = "0 0 3 * * *", zone = "Asia/Shanghai")
    @SchedulerLock(name = "academyDailyRefresh", lockAtMostFor = "PT10M", lockAtLeastFor = "PT1M")
    public void refreshDailyAcademies() {
        int done = officerService.refreshAllAcademies();
        log.info("军校每日推荐刷新完成 {} 座城市", done);
    }
}
