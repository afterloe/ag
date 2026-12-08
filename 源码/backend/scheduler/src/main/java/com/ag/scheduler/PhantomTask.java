package com.ag.scheduler;

import com.ag.application.PhantomRankService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

import java.util.Map;

/** 域外黑洞：返程还兵+参与奖（每 10 秒）；每日 10:00 榜单结算发奖（10:00:30 避开边界）。 */
@Component
public class PhantomTask {

    private static final Logger log = LoggerFactory.getLogger(PhantomTask.class);

    private final PhantomRankService rankService;

    public PhantomTask(PhantomRankService rankService) {
        this.rankService = rankService;
    }

    @Scheduled(fixedDelay = 10000, initialDelay = 20000)
    @SchedulerLock(name = "phantomReturns", lockAtMostFor = "PT9S")
    public void returns() {
        int n = rankService.settleReturns(100);
        if (n > 0) log.info("域外黑洞返程结算 {} 笔", n);
    }

    @Scheduled(cron = "30 0 10 * * *", zone = "Asia/Shanghai")
    @SchedulerLock(name = "phantomRankSettle", lockAtMostFor = "PT30M", lockAtLeastFor = "PT1M")
    public void settle() {
        Map<String, Object> stat = rankService.settleRank();
        log.info("域外黑洞每日结算完成 gameDay={} 玩家={}", stat.get("gameDay"), stat.get("players"));
    }
}
