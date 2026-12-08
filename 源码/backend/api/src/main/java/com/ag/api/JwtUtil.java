package com.ag.api;

import io.jsonwebtoken.Claims;
import io.jsonwebtoken.Jwts;
import io.jsonwebtoken.security.Keys;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.stereotype.Component;

import javax.crypto.SecretKey;
import java.nio.charset.StandardCharsets;
import java.util.Date;

/** JWT 无状态认证（23-技术选型）；M1 用拦截器实现，M2 迁移 Spring Security 全套。 */
@Component
public class JwtUtil {

    @Value("${ag.jwt.secret:change-me-in-prod-32bytes-minimum!!}")
    private String secret;

    @Value("${ag.jwt.ttl-hours:72}")
    private int ttlHours;

    private SecretKey key() {
        return Keys.hmacShaKeyFor(secret.getBytes(StandardCharsets.UTF_8));
    }

    public String issue(long playerId, String jti) {
        Date now = new Date();
        return Jwts.builder()
                .setId(jti)
                .setSubject("player:" + playerId)
                .setIssuedAt(now)
                .setExpiration(new Date(now.getTime() + ttlHours * 3600_000L))
                .signWith(key())
                .compact();
    }

    /** 返回 playerId；解析失败抛 4xxx */
    public long verify(String token) {
        try {
            Claims claims = Jwts.parserBuilder().setSigningKey(key()).build()
                    .parseClaimsJws(token).getBody();
            return Long.parseLong(claims.getSubject().substring("player:".length()));
        } catch (Exception e) {
            throw new com.ag.common.BizException(com.ag.common.ErrorCode.UNAUTHORIZED, "token 无效");
        }
    }
}
