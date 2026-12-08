package com.ag.scheduler;

import com.ag.application.ExpeditionSettleService;
import com.ag.application.LiveBattleService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.boot.context.event.ApplicationReadyEvent;
import org.springframework.context.event.EventListener;
import org.springframework.core.Ordered;
import org.springframework.core.annotation.Order;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/**
 * 出征到点结算任务（24 §5.2）：每 5 秒扫描到点的去程/返程。
 * 去程到点 → 战斗（BattleEngine）→ 战报入库 → 返程；返程到点 → 发幸存部队与战利品。
 */
@Component
public class ExpeditionSettleTask {

    private static final Logger log = LoggerFactory.getLogger(ExpeditionSettleTask.class);

    private final ExpeditionSettleService expeditionSettleService;
    private final LiveBattleService liveBattleService;

    public ExpeditionSettleTask(ExpeditionSettleService expeditionSettleService,
                                LiveBattleService liveBattleService) {
        this.expeditionSettleService = expeditionSettleService;
        this.liveBattleService = liveBattleService;
    }

    @Scheduled(fixedDelay = 5000, initialDelay = 15000)
    @SchedulerLock(name = "expeditionSettle", lockAtMostFor = "PT4S")
    public void settle() {
        liveBattleService.tick();
        int done = expeditionSettleService.settleDue(100);
        if (done > 0) {
            log.info("出征结算完成 {} 笔", done);
        }
    }

    /** 启动补结算：进程停机期间到点的出征不应继续卡在“剩余 0 秒”。 */
    @Order(Ordered.LOWEST_PRECEDENCE)
    @EventListener(ApplicationReadyEvent.class)
    public void settleOnStartup() {
        liveBattleService.tick();
        int done = expeditionSettleService.settleDue(100);
        if (done > 0) {
            log.info("启动补结算出征 {} 笔", done);
        }
    }
}
