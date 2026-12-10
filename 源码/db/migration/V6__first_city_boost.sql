-- V6：开局体验调整——首城初始资源 5 万/种、人口 300（存量城市一次性补齐）
UPDATE city SET food = 50000, stone = 50000, oil = 50000, rare = 50000;
UPDATE city SET population = 300, idle_pop = 300 - working_pop;
