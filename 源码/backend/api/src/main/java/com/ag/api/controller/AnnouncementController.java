package com.ag.api.controller;

import com.ag.api.CurrentUser;
import com.ag.application.AnnouncementService;
import com.ag.common.ApiResponse;
import com.ag.config.GameConfigHolder;
import org.springframework.web.bind.annotation.*;

import java.util.Map;

/** 公告 / 系统邮件：列表、未读数、已读、附件领取。 */
@RestController
public class AnnouncementController {

    private final AnnouncementService announcementService;

    public AnnouncementController(AnnouncementService announcementService) {
        this.announcementService = announcementService;
    }

    @GetMapping("/api/announcements")
    public ApiResponse<Map<String, Object>> list() {
        return ApiResponse.ok(announcementService.list(CurrentUser.get()), GameConfigHolder.version());
    }

    @GetMapping("/api/announcements/unread")
    public ApiResponse<Map<String, Object>> unread() {
        return ApiResponse.ok(Map.of("unread", announcementService.unread(CurrentUser.get())),
                GameConfigHolder.version());
    }

    @PostMapping("/api/announcements/{id}/read")
    public ApiResponse<Map<String, Object>> read(@PathVariable long id) {
        announcementService.markRead(CurrentUser.get(), id);
        return ApiResponse.ok(Map.of("ok", true), GameConfigHolder.version());
    }

    @PostMapping("/api/announcements/{id}/claim")
    public ApiResponse<Map<String, Object>> claim(@PathVariable long id) {
        return ApiResponse.ok(announcementService.claim(CurrentUser.get(), id), GameConfigHolder.version());
    }
}
