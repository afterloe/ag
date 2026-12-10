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

    /// 对齐 Java `modulusBase64()`：BigInteger.toByteArray()，2048 位模数带前导 0x00（257 字节）。
    pub fn modulus_b64(&self) -> String {
        use rsa::traits::PublicKeyParts;
        let n = self.key.n().to_bytes_be();
        let mut bytes = Vec::with_capacity(n.len() + 1);
        bytes.push(0u8);
        bytes.extend_from_slice(&n);
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// 对齐 Java `exponentBase64()`：65537 → 3 字节 01 00 01。
    pub fn exponent_b64(&self) -> String {
        use rsa::traits::PublicKeyParts;
        base64::engine::general_purpose::STANDARD.encode(self.key.e().to_bytes_be())
    }

    pub fn decrypt(&self, cipher_b64: &str) -> Result<String, ApiError> {
        // 对齐 Java `decrypt`：空密文 / 解码失败 / 解密失败统一 `参数错误: 登录失败，请重试`
        let fail = || ApiError::param("登录失败，请重试");
        if cipher_b64.trim().is_empty() {
            return Err(fail());
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(cipher_b64).map_err(|_| fail())?;
        let plain = self.key.decrypt(Oaep::new::<Sha256>(), &bytes).map_err(|_| fail())?;
        String::from_utf8(plain).map_err(|_| fail())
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
        // 对齐 Java：UUID 去横线后的 32 位十六进制
        let id: String = buf.iter().map(|b| format!("{b:02x}")).collect();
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

/// 滑块验证码图片：逐行复刻 Java `CaptchaService.backgroundSvg/pieceSvg`。
/// 320×180 渐变底图 + 18 个随机圆环 + 10 条斜线 + 64×64 虚线缺口（y=58），
/// 滑块为 64×64 渐变碎片。返回值均为 `data:image/svg+xml;base64,...`。
pub fn captcha_svgs(target: i32) -> (String, String) {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let (w, h) = (320i32, 180i32);
    let gap_x = ((target as f64 / 100.0) * (w - 64) as f64).round() as i32;
    let c1 = random_hex(&mut rng, 40, 90);
    let c2 = random_hex(&mut rng, 20, 55);

    let mut s = String::new();
    s.push_str(&format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='0 0 {w} {h}'>"
    ));
    s.push_str("<defs><linearGradient id='g' x1='0' y1='0' x2='1' y2='1'>");
    s.push_str(&format!("<stop offset='0' stop-color='#{c1}'/><stop offset='1' stop-color='#{c2}'/>"));
    s.push_str("</linearGradient><radialGradient id='r' cx='.3' cy='.2' r='.9'>");
    s.push_str("<stop offset='0' stop-color='#67e8f9' stop-opacity='.30'/><stop offset='1' stop-color='#020617' stop-opacity='0'/>");
    s.push_str("</radialGradient></defs>");
    s.push_str("<rect width='320' height='180' fill='url(#g)'/>");
    s.push_str("<rect width='320' height='180' fill='url(#r)'/>");
    // 等高线式背景：随机圆环与斜线，中心缺口不会被误认为图形
    for _ in 0..18 {
        let x = rng.gen_range(0..320);
        let y = rng.gen_range(0..180);
        let r = 10 + rng.gen_range(0..42);
        let opacity = 2.0 + f64::from(rng.gen_range(0..8)) / 100.0;
        s.push_str(&format!(
            "<circle cx='{x}' cy='{y}' r='{r}' fill='none' stroke='#a5f3fc' stroke-opacity='{opacity}' stroke-width='1'/>"
        ));
    }
    for _ in 0..10 {
        let x = rng.gen_range(0..320);
        let y = rng.gen_range(0..180);
        let dx = 20 + rng.gen_range(0..50);
        let dy = rng.gen_range(0..18) - 9;
        s.push_str(&format!(
            "<path d='M{x} {y} l{dx} {dy}' stroke='#e0f2fe' stroke-opacity='.10'/>"
        ));
    }
    s.push_str(&format!(
        "<rect x='{gap_x}' y='58' width='64' height='64' rx='12' fill='#06121c' fill-opacity='.90' stroke='#67e8f9' stroke-width='2' stroke-dasharray='7 5'/>"
    ));
    s.push_str(&format!(
        "<rect x='{}' y='65' width='50' height='50' rx='8' fill='none' stroke='#22d3ee' stroke-opacity='.25'/>",
        gap_x + 7
    ));
    s.push_str("</svg>");

    let piece = "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='64' viewBox='0 0 64 64'>\
<defs><linearGradient id='p' x1='0' y1='0' x2='1' y2='1'>\
<stop offset='0' stop-color='#67e8f9'/><stop offset='.55' stop-color='#0891b2'/><stop offset='1' stop-color='#164e63'/>\
</linearGradient></defs>\
<rect x='5' y='5' width='54' height='54' rx='11' fill='url(#p)' stroke='#cffafe' stroke-width='2'/>\
<rect x='13' y='13' width='38' height='38' rx='7' fill='none' stroke='#ecfeff' stroke-opacity='.55'/>\
<path d='M32 19l9 13-9 13-9-13z' fill='#ecfeff' fill-opacity='.88'/>\
<path d='M32 25l4 7-4 7-4-7z' fill='#0e7490'/></svg>";
    (svg_data_uri(&s), svg_data_uri(piece))
}

fn svg_data_uri(svg: &str) -> String {
    format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(svg.as_bytes())
    )
}

fn random_hex<R: rand::Rng + ?Sized>(rng: &mut R, min: i32, max: i32) -> String {
    let v = min + rng.gen_range(0..(max - min));
    format!("{v:02x}")
}
