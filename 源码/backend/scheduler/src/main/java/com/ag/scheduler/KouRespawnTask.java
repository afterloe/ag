package com.ag.scheduler;

import com.ag.application.KouRespawnService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/**
 * 寇 2h 重刷任务（24 §5.2）：每 5 分钟扫描到期寇。
 * 说明：主口径为 ZSet 到点队列；此扫描兜底 ZSet 丢失（如 Redis 灾后重建遗漏），两者幂等（Redis 锁 + 快照替换）。
 */
@Component
public class KouRespawnTask {

    private static final Logger log = LoggerFactory.getLogger(KouRespawnTask.class);

    private final KouRespawnService kouRespawnService;

    public KouRespawnTask(KouRespawnService kouRespawnService) {
        this.kouRespawnService = kouRespawnService;
    }

    @Scheduled(fixedDelay = 300_000, initialDelay = 30_000)
    @SchedulerLock(name = "kouRespawn", lockAtMostFor = "PT4M", lockAtLeastFor = "PT1M")
    public void respawnDueKou() {
        int done = kouRespawnService.respawnDue(100);
        if (done > 0) {
            log.info("寇重刷完成 {} 个", done);
        }
    }
}
