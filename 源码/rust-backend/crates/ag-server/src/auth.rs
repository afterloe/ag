//! 认证：JWT(HS256) + RSA 密码解密 + 滑动验证码（对齐 Java AuthService/JwtUtil/PasswordCipherService/CaptchaService）。

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::RngCore;
use rsa::pkcs8::EncodePublicKey;
use rsa::Oaep;
use rsa::RsaPrivateKey;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::sync::Mutex;

use crate::error::ApiError;

type HmacSha256 = Hmac<Sha256>;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Clone)]
pub struct Jwt {
    pub secret: String,
    pub ttl_hours: i64,
}

fn sign(secret: &str, msg: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(msg.as_bytes());
    B64.encode(mac.finalize().into_bytes())
}

/// 历史遗留密钥：Java 侧曾以源码默认值运行，用其签发的登录态在切换后仍需有效。
const LEGACY_SECRET: &str = "change-me-in-prod-32bytes-minimum!!";

impl Jwt {
    pub fn issue(&self, player_id: i64) -> String {
        let now = chrono::Utc::now().timestamp();
        let mut jti = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut jti);
        let claims = Claims {
            sub: format!("player:{player_id}"),
            jti: B64.encode(jti),
            iat: now,
            exp: now + self.ttl_hours * 3600,
        };
        let header = B64.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = B64.encode(serde_json::to_vec(&claims).expect("jwt payload"));
        let signing_input = format!("{header}.{payload}");
        let sig = sign(&self.secret, &signing_input);
        format!("{signing_input}.{sig}")
    }

    pub fn verify(&self, token: &str) -> Option<i64> {
        let mut parts = token.split('.');
        let header = parts.next()?;
        let payload = parts.next()?;
        let sig = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        let signing_input = format!("{header}.{payload}");
        // 先按当前密钥校验，失败再回退到历史默认密钥（保留切换前签发的登录态）
        let mut ok = false;
        for secret in [self.secret.as_str(), LEGACY_SECRET] {
            let expect = sign(secret, &signing_input);
            if expect.len() != sig.len() {
                continue;
            }
            let diff = expect.bytes().zip(sig.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b));
            if diff == 0 {
                ok = true;
                break;
            }
        }
        if !ok {
            return None;
        }
        let bytes = B64.decode(payload).ok()?;
        let claims: Claims = serde_json::from_slice(&bytes).ok()?;
        if claims.exp < chrono::Utc::now().timestamp() {
            return None;
        }
        claims.sub.strip_prefix("player:")?.parse().ok()
    }
}

/// 认证提取器：Authorization: Bearer <token>
pub struct Player {
    pub id: i64,
}

impl FromRequestParts<std::sync::Arc<crate::AppState>> for Player {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &std::sync::Arc<crate::AppState>) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| ApiError::new(crate::error::UNAUTHORIZED, "未登录: 缺少有效凭证"))?;
        let id = state
            .jwt
            .verify(token)
            .ok_or_else(|| ApiError::new(crate::error::UNAUTHORIZED, "未登录: token 无效"))?;
        Ok(Player { id })
    }
}

/// RSA 密码解密器：进程内 2048 位密钥对，公钥以 SPKI DER(base64) 下发。
pub struct PasswordCipher {
    key: RsaPrivateKey,
}

impl PasswordCipher {
    pub fn generate() -> Self {
        let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).expect("rsa key");
        PasswordCipher { key }
    }

    pub fn public_key_b64(&self) -> String {
        let der = self.key.to_public_key().to_public_key_der().expect("spki der");
        base64::engine::general_purpose::STANDARD.encode(der.as_bytes())
    }

    pub fn decrypt(&self, cipher_b64: &str) -> Result<String, ApiError> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(cipher_b64)
            .map_err(|_| ApiError::param("密码密文格式错误"))?;
        let plain = self
            .key
            .decrypt(Oaep::new::<Sha256>(), &bytes)
            .map_err(|_| ApiError::param("密码解密失败，请刷新页面重试"))?;
        String::from_utf8(plain).map_err(|_| ApiError::param("密码解码失败"))
    }
}

/// 滑动验证码：一次性、120 秒有效、±4.5 容差。
pub struct CaptchaStore {
    map: Mutex<std::collections::HashMap<String, (i32, i64)>>,
}

pub const CAPTCHA_TOLERANCE: f64 = 4.5;

impl CaptchaStore {
    pub fn new() -> Self {
        CaptchaStore { map: Mutex::new(Default::default()) }
    }

    pub fn issue(&self) -> (String, i32) {
        let mut buf = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut buf);
        let id = B64.encode(buf);
        let target = 15 + (rand::random::<u32>() % 71) as i32; // 15..=85
        let mut map = self.map.lock().unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        map.retain(|_, (_, created)| now - *created < 120_000);
        map.insert(id.clone(), (target, now));
        (id, target)
    }

    pub fn check(&self, id: &str, offset: f64) -> bool {
        let mut map = self.map.lock().unwrap();
        let now = chrono::Utc::now().timestamp_millis();
        match map.remove(id) {
            Some((target, created)) if now - created < 120_000 => {
                (target as f64 - offset).abs() <= CAPTCHA_TOLERANCE
            }
            _ => false,
        }
    }
}
