package com.ag.application;

import com.ag.common.BizException;
import com.ag.common.ErrorCode;
import org.springframework.stereotype.Component;

import javax.crypto.Cipher;
import javax.crypto.spec.OAEPParameterSpec;
import javax.crypto.spec.PSource;
import java.nio.charset.StandardCharsets;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.interfaces.RSAPublicKey;
import java.security.spec.MGF1ParameterSpec;
import java.util.Base64;

/**
 * 登录/注册密码传输加密：浏览器用 RSA-OAEP(SHA-256) 公钥加密，服务端私钥解密后再 BCrypt 校验。
 * 私钥只在进程内存中生成，不落盘；公钥通过 /api/auth/public-key 下发。
 */
@Component
public class PasswordCipherService {

    private final KeyPair keyPair;

    public PasswordCipherService() {
        try {
            KeyPairGenerator generator = KeyPairGenerator.getInstance("RSA");
            generator.initialize(2048);
            this.keyPair = generator.generateKeyPair();
        } catch (Exception e) {
            throw new IllegalStateException("无法初始化密码传输密钥", e);
        }
    }

    public String publicKeyBase64() {
        return Base64.getEncoder().encodeToString(keyPair.getPublic().getEncoded());
    }

    /** 供无 DER 解析库的客户端使用。 */
    public String modulusBase64() {
        return Base64.getEncoder().encodeToString(((RSAPublicKey) keyPair.getPublic()).getModulus().toByteArray());
    }

    public String exponentBase64() {
        return Base64.getEncoder().encodeToString(((RSAPublicKey) keyPair.getPublic()).getPublicExponent().toByteArray());
    }

    public String decrypt(String cipherText) {
        if (cipherText == null || cipherText.isBlank()) {
            throw new BizException(ErrorCode.PARAM_INVALID, "登录失败，请重试");
        }
        try {
            byte[] encrypted = Base64.getDecoder().decode(cipherText);
            Cipher cipher = Cipher.getInstance("RSA/ECB/OAEPWithSHA-256AndMGF1Padding");
            OAEPParameterSpec spec = new OAEPParameterSpec(
                    "SHA-256", "MGF1", MGF1ParameterSpec.SHA256, PSource.PSpecified.DEFAULT);
            cipher.init(Cipher.DECRYPT_MODE, keyPair.getPrivate(), spec);
            return new String(cipher.doFinal(encrypted), StandardCharsets.UTF_8);
        } catch (Exception e) {
            throw new BizException(ErrorCode.PARAM_INVALID, "登录失败，请重试");
        }
    }
}
