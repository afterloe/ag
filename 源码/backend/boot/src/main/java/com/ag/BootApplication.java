package com.ag;

import com.ag.config.GameConfigHolder;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.ExpeditionMapper;
import com.ag.infra.mapper.KouMapper;
import com.ag.infra.mapper.PlayerMapper;
import com.ag.infra.mapper.TileMapper;
import org.mybatis.spring.annotation.MapperScan;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Bean;

/**
 * 聚合启动（21-工程分包图）：boot 依赖全部模块，平时打单体 jar；
 * battle（domain 内纯函数）出现 CPU 瓶颈时可单独拆 battle-service。
 */
@SpringBootApplication(scanBasePackages = "com.ag")
@MapperScan(basePackageClasses = {PlayerMapper.class, TileMapper.class, CityMapper.class,
        ExpeditionMapper.class, KouMapper.class})
public class BootApplication {

    public static void main(String[] args) {
        SpringApplication.run(BootApplication.class, args);
    }

    /** GameConfigHolder 纯静态工具，注册为 Bean 仅为便于 healthcheck 观察 configVersion */
    @Bean
    public String configVersion() {
        return GameConfigHolder.version();
    }
}
