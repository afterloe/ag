package com.ag.scheduler;

import com.ag.application.TradeService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/** 资源交易中心配送：每 5 秒推进到点订单与排队订单。 */
@Component
public class TradeSettleTask {

    private static final Logger log = LoggerFactory.getLogger(TradeSettleTask.class);

    private final TradeService tradeService;

    public TradeSettleTask(TradeService tradeService) {
        this.tradeService = tradeService;
    }

    @Scheduled(fixedDelay = 5_000, initialDelay = 3_000)
    @SchedulerLock(name = "tradeSettle", lockAtMostFor = "PT2M", lockAtLeastFor = "PT1S")
    public void settle() {
        int cities = tradeService.settleAll();
        if (cities > 0) log.info("交易配送结算完成 {} 座城市", cities);
    }
}
