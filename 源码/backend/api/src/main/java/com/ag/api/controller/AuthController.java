package com.ag.api.controller;

import com.ag.application.AuthService;
import com.ag.application.CaptchaService;
import com.ag.application.PasswordCipherService;
import com.ag.common.ApiResponse;
import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.config.GameConfigHolder;
import com.ag.api.CurrentUser;
import com.ag.api.JwtUtil;
import org.springframework.web.bind.annotation.*;

import java.util.HashMap;
import java.util.Map;

/** 注册 / 登录 / 登出（4xxx 权限段演示：注销走 JWT 黑名单键）。 */
@RestController
@RequestMapping("/api/auth")
public class AuthController {

    private final AuthService authService;
    private final JwtUtil jwtUtil;
    private final CaptchaService captchaService;
    private final PasswordCipherService passwordCipherService;

    public AuthController(AuthService authService, JwtUtil jwtUtil, CaptchaService captchaService,
                          PasswordCipherService passwordCipherService) {
        this.authService = authService;
        this.jwtUtil = jwtUtil;
        this.captchaService = captchaService;
        this.passwordCipherService = passwordCipherService;
    }

    @GetMapping("/captcha")
    public ApiResponse<Map<String, Object>> captcha() {
        return ApiResponse.ok(captchaService.create(), GameConfigHolder.version());
    }

    @GetMapping("/public-key")
    public ApiResponse<Map<String, Object>> publicKey() {
        Map<String, Object> data = new HashMap<>();
        data.put("algorithm", "RSA-OAEP-256");
        data.put("publicKey", passwordCipherService.publicKeyBase64());
        data.put("modulus", passwordCipherService.modulusBase64());
        data.put("exponent", passwordCipherService.exponentBase64());
        return ApiResponse.ok(data, GameConfigHolder.version());
    }

    @PostMapping("/register")
    public ApiResponse<Map<String, Object>> register(@RequestBody Map<String, String> body) {
        requireCaptcha(body);
        long playerId = authService.register(
                body.get("username"), password(body),
                body.getOrDefault("cityName", "新城"),
                body.getOrDefault("troopAbbr", "部"));
        Map<String, Object> data = new HashMap<>();
        data.put("playerId", playerId);
        data.put("token", jwtUtil.issue(playerId, AuthService.newJti()));
        return ApiResponse.ok(data, GameConfigHolder.version());
    }

    @PostMapping("/login")
    public ApiResponse<Map<String, Object>> login(@RequestBody Map<String, String> body) {
        requireCaptcha(body);
        String subject = authService.login(body.get("username"), password(body));
        long playerId = Long.parseLong(subject.substring("player:".length()));
        Map<String, Object> data = new HashMap<>();
        data.put("playerId", playerId);
        data.put("token", jwtUtil.issue(playerId, AuthService.newJti()));
        return ApiResponse.ok(data, GameConfigHolder.version());
    }

    private String password(Map<String, String> body) {
        return passwordCipherService.decrypt(body.get("passwordCipher"));
    }

    private void requireCaptcha(Map<String, String> body) {
        Double offset = null;
        try {
            if (body.get("captchaOffset") != null) offset = Double.parseDouble(body.get("captchaOffset"));
        } catch (NumberFormatException ignored) { }
        if (!captchaService.verify(body.get("captchaId"), offset)) {
            throw new BizException(ErrorCode.PARAM_INVALID, "滑块验证失败，请重新拖动验证");
        }
    }

    @PostMapping("/logout")
    public ApiResponse<Void> logout() {
        // M1：前端丢弃 token 即可；M2：jti 写入 Redis 黑名单 session:jwt:deny:{jti}
        CurrentUser.clear();
        return ApiResponse.ok(null, GameConfigHolder.version());
    }
}
