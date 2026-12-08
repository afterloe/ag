package com.ag.scheduler;

import com.ag.application.ProductionService;
import net.javacrumbs.shedlock.spring.annotation.SchedulerLock;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.scheduling.annotation.Scheduled;
import org.springframework.stereotype.Component;

/** 训练队列到点结算：每 5 秒把到点订单发放到城市存量。 */
@Component
public class ProductionSettleTask {

    private static final Logger log = LoggerFactory.getLogger(ProductionSettleTask.class);

    private final ProductionService productionService;

    public ProductionSettleTask(ProductionService productionService) {
        this.productionService = productionService;
    }

    @Scheduled(fixedDelay = 5_000, initialDelay = 3_000)
    @SchedulerLock(name = "productionSettle", lockAtMostFor = "PT1M", lockAtLeastFor = "PT1S")
    public void settle() {
        int cities = productionService.settleDueAll();
        if (cities > 0) log.info("训练队列结算完成 {} 座城市", cities);
    }
}
