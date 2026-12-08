package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import com.ag.infra.mapper.CityMapper;
import com.ag.infra.mapper.PlayerMapper;
import com.ag.infra.mapper.TileMapper;
import org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.time.OffsetDateTime;
import java.util.UUID;

/**
 * 注册登录（US-1-1）：输入城市名/部队简称 → 平原随机出生（01 §1）。
 * 密码 BCrypt；JWT 由 api 层签发。
 */
@Service
public class AuthService {

    private final PlayerMapper playerMapper;
    private final TileMapper tileMapper;
    private final CityMapper cityMapper;
    private final SignInService signInService;
    private final BCryptPasswordEncoder encoder = new BCryptPasswordEncoder();

    public AuthService(PlayerMapper playerMapper, TileMapper tileMapper, CityMapper cityMapper,
                       SignInService signInService) {
        this.playerMapper = playerMapper;
        this.tileMapper = tileMapper;
        this.cityMapper = cityMapper;
        this.signInService = signInService;
    }

    @Transactional
    public long register(String username, String password, String cityName, String troopAbbr) {
        if (username == null || username.length() < 3 || password == null || password.length() < 6) {
            throw new BizException(ErrorCode.PARAM_INVALID);
        }
        if (playerMapper.findByUsername(username) != null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "账号已存在");
        }
        TileMapper.Tile plain = tileMapper.findRandomPlain();
        if (plain == null) {
            throw new BizException(ErrorCode.STATE_CONFLICT, "无可用出生平原");
        }
        Long playerId = playerMapper.insert(username, encoder.encode(password));
        cityMapper.insert(playerId, cityName, troopAbbr, plain.id, OffsetDateTime.now());
        tileMapper.updateStatus(plain.id, 2, null, OffsetDateTime.now()); // 2=玩家城市
        signInService.grantRegistration(playerId); // 注册礼包，与建号同事务
        return playerId;
    }

    public String login(String username, String password) {
        PlayerMapper.Player p = playerMapper.findByUsername(username);
        if (p == null || !encoder.matches(password, p.passwordHash)) {
            throw new BizException(ErrorCode.UNAUTHORIZED, "账号或密码错误");
        }
        return "player:" + p.id;
    }

    /** JWT 失效随机 jti，供黑名单使用 */
    public static String newJti() { return UUID.randomUUID().toString(); }
}
