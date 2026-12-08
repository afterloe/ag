package com.ag.api.ws;

import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.web.socket.TextMessage;
import org.springframework.web.socket.WebSocketSession;
import org.springframework.web.socket.config.annotation.EnableWebSocket;
import org.springframework.web.socket.config.annotation.WebSocketConfigurer;
import org.springframework.web.socket.config.annotation.WebSocketHandlerRegistry;
import org.springframework.web.socket.handler.TextWebSocketHandler;

import java.io.IOException;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * WebSocket（25-API设计规范）：/ws/report 战报、/ws/notice 被攻击/被侦查提醒。
 * 推送只带 id，详情由前端拉取，防丢消息状态不一致。
 */
@Configuration
@EnableWebSocket
public class WsConfig implements WebSocketConfigurer {

    private static final Map<String, WebSocketSession> SESSIONS = new ConcurrentHashMap<>();

    @Bean
    public static TextWebSocketHandler pushHandler() {
        return new TextWebSocketHandler() {
            @Override
            public void afterConnectionEstablished(WebSocketSession session) {
                SESSIONS.put(session.getId(), session);
            }

            @Override
            public void afterConnectionClosed(WebSocketSession session, org.springframework.web.socket.CloseStatus status) {
                SESSIONS.remove(session.getId());
            }
        };
    }

    @Override
    public void registerWebSocketHandlers(WebSocketHandlerRegistry registry) {
        registry.addHandler(pushHandler(), "/ws/report", "/ws/notice").setAllowedOrigins("*");
    }

    /** 推送只带 id（/ws/report、/ws/notice 共用通道演示） */
    public static void push(String json) throws IOException {
        for (WebSocketSession s : SESSIONS.values()) {
            if (s.isOpen()) s.sendMessage(new TextMessage(json));
        }
    }
}
