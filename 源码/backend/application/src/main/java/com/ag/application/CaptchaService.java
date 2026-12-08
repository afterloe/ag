package com.ag.application;

import org.springframework.stereotype.Service;

import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.Base64;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 滑块验证码：服务端只保存目标百分比与过期时间，前端拿到“缺口底图 + 滑块图”，
 * 拖动后把位移百分比随登录一起提交，由服务端比对。挑战一次性使用。
 */
@Service
public class CaptchaService {

    private static final SecureRandom RANDOM = new SecureRandom();
    private static final long TTL_MS = 120_000L;
    private static final double TOLERANCE = 4.5;

    private final Map<String, Challenge> challenges = new ConcurrentHashMap<>();

    public Map<String, Object> create() {
        long now = System.currentTimeMillis();
        challenges.entrySet().removeIf(e -> e.getValue().expiresAt < now);
        String id = UUID.randomUUID().toString().replace("-", "");
        int target = 15 + RANDOM.nextInt(71); // 15..85，保证缺口两端留白
        challenges.put(id, new Challenge(target, now + TTL_MS));

        String bg = svgDataUri(backgroundSvg(target));
        String piece = svgDataUri(pieceSvg());
        return Map.of("id", id, "bg", bg, "piece", piece, "expiresIn", TTL_MS / 1000);
    }

    /**
     * 偏移量是 0..100 的百分比：0 表示滑块最左，100 表示最右。
     */
    public boolean verify(String id, Double offset) {
        if (id == null || offset == null) return false;
        Challenge c = challenges.remove(id);
        if (c == null || c.expiresAt < System.currentTimeMillis()) return false;
        return Math.abs(c.target - offset) <= TOLERANCE;
    }

    private String backgroundSvg(int target) {
        int w = 320, h = 180;
        int gapX = (int) Math.round((target / 100.0) * (w - 64));
        String c1 = randomHex(40, 90), c2 = randomHex(20, 55);
        StringBuilder s = new StringBuilder();
        s.append("<svg xmlns='http://www.w3.org/2000/svg' width='").append(w).append("' height='").append(h)
         .append("' viewBox='0 0 ").append(w).append(' ').append(h).append("'>");
        s.append("<defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'>")
         .append("<stop offset='0' stop-color='#").append(c1).append("'/><stop offset='1' stop-color='#").append(c2)
         .append("'/></linearGradient><radialGradient id='r' cx='.3' cy='.2' r='.9'>")
         .append("<stop offset='0' stop-color='#67e8f9' stop-opacity='.30'/><stop offset='1' stop-color='#020617' stop-opacity='0'/>")
         .append("</radialGradient></defs>");
        s.append("<rect width='320' height='180' fill='url(#g)'/>");
        s.append("<rect width='320' height='180' fill='url(#r)'/>");
        // 等高线式背景：随机圆环与斜线，中心缺口不会被误认为图形
        for (int i = 0; i < 18; i++) {
            int x = RANDOM.nextInt(320), y = RANDOM.nextInt(180), r = 10 + RANDOM.nextInt(42);
            s.append("<circle cx='").append(x).append("' cy='").append(y).append("' r='").append(r)
             .append("' fill='none' stroke='#a5f3fc' stroke-opacity='").append(2 + RANDOM.nextInt(8) / 100.0)
             .append("' stroke-width='1'/>");
        }
        for (int i = 0; i < 10; i++) {
            int x = RANDOM.nextInt(320), y = RANDOM.nextInt(180);
            s.append("<path d='M").append(x).append(' ').append(y).append(" l").append(20 + RANDOM.nextInt(50))
             .append(' ').append(RANDOM.nextInt(18) - 9).append("' stroke='#e0f2fe' stroke-opacity='.10'/>");
        }
        s.append("<rect x='").append(gapX).append("' y='58' width='64' height='64' rx='12' fill='#06121c' fill-opacity='.90' stroke='#67e8f9' stroke-width='2' stroke-dasharray='7 5'/>");
        s.append("<rect x='").append(gapX + 7).append("' y='65' width='50' height='50' rx='8' fill='none' stroke='#22d3ee' stroke-opacity='.25'/>");
        s.append("</svg>");
        return s.toString();
    }

    private String pieceSvg() {
        return "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='64' viewBox='0 0 64 64'>" +
                "<defs><linearGradient id='p' x1='0' y1='0' x2='1' y2='1'>" +
                "<stop offset='0' stop-color='#67e8f9'/><stop offset='.55' stop-color='#0891b2'/><stop offset='1' stop-color='#164e63'/>" +
                "</linearGradient></defs>" +
                "<rect x='5' y='5' width='54' height='54' rx='11' fill='url(#p)' stroke='#cffafe' stroke-width='2'/>" +
                "<rect x='13' y='13' width='38' height='38' rx='7' fill='none' stroke='#ecfeff' stroke-opacity='.55'/>" +
                "<path d='M32 19l9 13-9 13-9-13z' fill='#ecfeff' fill-opacity='.88'/>" +
                "<path d='M32 25l4 7-4 7-4-7z' fill='#0e7490'/>" +
                "</svg>";
    }

    private String svgDataUri(String svg) {
        return "data:image/svg+xml;base64," + Base64.getEncoder().encodeToString(svg.getBytes(StandardCharsets.UTF_8));
    }

    private String randomHex(int min, int max) {
        int v = min + RANDOM.nextInt(max - min);
        return String.format("%02x", v);
    }

    private record Challenge(int target, long expiresAt) {}
}
