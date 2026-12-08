package com.ag.scheduler;

import com.ag.application.WildlandDecayService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/** 野地 28h 掉级扫描（01 §10.2）：每 5 分钟兜底扫描到期地块。 */
@Component
public class WildlandDecayTask {

    private static final Logger log = LoggerFactory.getLogger(WildlandDecayTask.class);

    private final WildlandDecayService wildlandDecayService;

    public WildlandDecayTask(WildlandDecayService wildlandDecayService) {
        this.wildlandDecayService = wildlandDecayService;
    }

    @Scheduled(fixedDelay = 300_000, initialDelay = 45_000)
    @SchedulerLock(name = "wildlandDecay", lockAtMostFor = "PT4M", lockAtLeastFor = "PT1M")
    public void decayDueWildland() {
        int done = wildlandDecayService.decayDue(100);
        if (done > 0) {
            log.info("野地掉级完成 {} 块", done);
        }
    }
}
