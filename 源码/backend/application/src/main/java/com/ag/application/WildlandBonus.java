package com.ag.application;

/**
 * 野地加成（01-世界系统 §10.3/§10.4）：
 * 加成只看归属，不需要驻军；逐块相加、按资源分别计算，再与市长/科技按 6.1 乘法叠加。
 * 返回值为小数比例（0.30 = +30%）。
 */
public final class WildlandBonus {

    private WildlandBonus() {}

    public static final class Bonus {
        public final double food;
        public final double stone;
        public final double oil;
        public final double rare;

        public Bonus(double food, double stone, double oil, double rare) {
            this.food = food;
            this.stone = stone;
            this.oil = oil;
            this.rare = rare;
        }
    }

    public static Bonus of(int terrain, int level) {
        int lv = Math.max(1, Math.min(10, level));
        double small = 0.05 * lv;                 // 少量：等级 × 5%
        double large = 0.30 + (lv - 1) * 0.15;    // 大量：30% + (等级−1) × 15%
        return switch (terrain) {
            case 1 -> new Bonus(small, 0, 0, 0);                    // 平原
            case 2 -> new Bonus(0, large, 0, 0);                    // 山脉
            case 3 -> new Bonus(small, small, small, small);        // 海洋
            case 4 -> new Bonus(large, 0, 0, 0);                    // 草原
            case 5 -> new Bonus(0, 0, 0, large);                    // 森林
            case 6 -> new Bonus(0, 0, large, 0);                    // 沼泽
            case 7 -> new Bonus(0, large, 0, large);                // 海底森林
            case 8 -> new Bonus(0, 0, large, large);                // 海底油田
            default -> new Bonus(0, 0, 0, 0);
        };
    }

    /** 采集档位：平原/海洋为少量档，其余资源地形（山脉/草原/森林/沼泽/海底森林/海底油田）为大量档。 */
    public static boolean largeCollectionTier(int terrain) {
        return switch (terrain) {
            case 2, 4, 5, 6, 7, 8 -> true;
            default -> false;
        };
    }

    public static String terrainName(int terrain) {
        return switch (terrain) {
            case 1 -> "平原";
            case 2 -> "山脉";
            case 3 -> "海洋";
            case 4 -> "草原";
            case 5 -> "森林";
            case 6 -> "沼泽";
            case 7 -> "海底森林";
            case 8 -> "海底油田";
            default -> "未知地形";
        };
    }
}
