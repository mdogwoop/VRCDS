//! VRChat 设备扫码登录（Device Login）协议与状态机
//!
//! 流程：
//! 1. `POST /api/1/auth/device/code` -> 获取 `deviceCode` 与 `verificationUrlComplete`
//! 2. 在 3DS 上屏居中渲染 `verificationUrlComplete` 二维码，提示需安装 VRChat 官方 App 扫码
//! 3. 按 `interval` 轮询 `POST /api/1/auth/device/status` -> 授权成功后提取 `Set-Cookie: auth=...`

use compact_str::CompactString;
use serde::Deserialize;

/// 申请设备登录码的相对路径
pub const DEVICE_CODE_PATH: &str = "/auth/device/code";

/// 轮询设备登录状态的相对路径
pub const DEVICE_STATUS_PATH: &str = "/auth/device/status";

/// Basic Auth 账号密码登录路径
pub const AUTH_USER_PATH: &str = "/auth/user";

/// 2FA TOTP 验证路径
pub const TWO_FACTOR_TOTP_PATH: &str = "/auth/twofactorauth/totp/verify";

/// 2FA 邮箱验证码路径
pub const TWO_FACTOR_EMAIL_PATH: &str = "/auth/twofactorauth/emailotp/verify";

/// 按 VRChat 官方规范对用户名与密码做 URI 编码并构造 `Authorization: Basic ...` 请求头
pub fn build_basic_auth_header(username: &str, password: &str) -> String {
    let raw = format!(
        "{}:{}",
        encode_uri_component(username.trim()),
        encode_uri_component(password.trim())
    );
    format!("Basic {}", base64_encode(raw.as_bytes()))
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &b in value.as_bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(char::from(b)),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// 账号密码登录结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BasicLoginOutcome {
    Authenticated,
    RequiresTwoFactor { is_email_otp: bool },
    Failed(CompactString),
}

#[derive(Deserialize)]
struct RawBasicLoginResp {
    #[serde(rename = "requiresTwoFactorAuth")]
    requires_two_factor: Option<Vec<CompactString>>,
    error: Option<RawApiError>,
}

/// 解析 `GET /auth/user` (Basic Auth) 响应
pub fn parse_basic_login_response(http_status: u16, body: &str) -> BasicLoginOutcome {
    if http_status == 200 {
        if let Ok(parsed) = serde_json::from_str::<RawBasicLoginResp>(body) {
            if let Some(methods) = parsed.requires_two_factor {
                if !methods.is_empty() {
                    // 优先使用 TOTP，否则使用邮箱验证码
                    let has_totp = methods.iter().any(|m| m.eq_ignore_ascii_case("totp"));
                    return BasicLoginOutcome::RequiresTwoFactor {
                        is_email_otp: !has_totp,
                    };
                }
            }
        }
        return BasicLoginOutcome::Authenticated;
    }
    let msg = serde_json::from_str::<RawBasicLoginResp>(body)
        .ok()
        .and_then(|r| r.error)
        .map(|e| e.message)
        .unwrap_or_else(|| CompactString::from(format!("登录失败 HTTP {http_status}")));
    BasicLoginOutcome::Failed(msg)
}

/// 设备登录授权会话信息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAuthSession {
    pub device_code: CompactString,
    pub verification_url: String,
    pub interval_secs: u16,
    pub expires_in_secs: u16,
}

/// 轮询设备登录状态的结果枚举
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevicePollStatus {
    /// 用户已在手机端确认，登录成功
    Approved { user_id: CompactString, display_name: CompactString },
    /// 等待用户扫码确认
    Pending,
    /// 服务端限流，需增大轮询间隔
    SlowDown,
    /// 二维码已过期，需自动重新拉取
    Expired,
    /// 用户拒绝授权
    Denied,
    /// 其他错误
    Failed(CompactString),
}

#[derive(Deserialize)]
struct RawDeviceCodeResp {
    #[serde(rename = "deviceCode", default)]
    device_code: CompactString,
    #[serde(rename = "verificationUrlComplete", default)]
    verification_url_complete: String,
    #[serde(default)]
    interval: Option<u64>,
    #[serde(rename = "expiresIn", default)]
    expires_in: Option<u64>,
}

/// 解析 `/auth/device/code` 响应，并严格校验验证链接必须指向 VRChat 官方域名
pub fn parse_device_code_response(http_status: u16, body: &str) -> Result<DeviceAuthSession, &'static str> {
    if http_status != 200 {
        return Err("申请设备登录码失败");
    }
    let raw: RawDeviceCodeResp = serde_json::from_str(body).map_err(|_| "解析设备码 JSON 失败")?;
    if raw.device_code.is_empty() {
        return Err("服务端未返回 deviceCode");
    }
    if !is_trusted_vrchat_device_url(&raw.verification_url_complete) {
        return Err("服务端返回了非官方的设备验证地址");
    }
    let interval_secs = raw.interval.unwrap_or(5).clamp(5, 60) as u16;
    let expires_in_secs = raw.expires_in.unwrap_or(300).clamp(1, 300) as u16;

    Ok(DeviceAuthSession {
        device_code: raw.device_code,
        verification_url: raw.verification_url_complete,
        interval_secs,
        expires_in_secs,
    })
}

/// 校验二维码链接必须是 `https://vrchat.com/home/device?...`
pub fn is_trusted_vrchat_device_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://vrchat.com/home/device") else {
        return false;
    };
    rest.is_empty() || rest.starts_with('?')
}

/// 构造 `/auth/device/status` 请求体
pub fn build_device_status_body(device_code: &str) -> String {
    format!(r#"{{"deviceCode":"{device_code}"}}"#)
}

#[derive(Deserialize)]
struct RawDeviceStatusResp {
    user: Option<RawApprovedUser>,
    error: Option<RawApiError>,
}

#[derive(Deserialize)]
struct RawApprovedUser {
    #[serde(default)]
    id: CompactString,
    #[serde(rename = "displayName", default)]
    display_name: CompactString,
}

#[derive(Deserialize)]
struct RawApiError {
    #[serde(default)]
    message: CompactString,
}

/// 解析 `/auth/device/status` 轮询响应
pub fn parse_device_status_response(http_status: u16, body: &str) -> DevicePollStatus {
    if http_status == 429 {
        return DevicePollStatus::SlowDown;
    }
    let parsed = serde_json::from_str::<RawDeviceStatusResp>(body).ok();
    if http_status == 200 {
        if let Some(user) = parsed.as_ref().and_then(|r| r.user.as_ref()) {
            if !user.id.is_empty() {
                return DevicePollStatus::Approved {
                    user_id: user.id.clone(),
                    display_name: user.display_name.clone(),
                };
            }
        }
        return DevicePollStatus::Pending;
    }

    let msg = parsed
        .and_then(|r| r.error)
        .map(|e| e.message)
        .unwrap_or_default();

    match msg.as_str() {
        "authorization_pending" => DevicePollStatus::Pending,
        "slow_down" => DevicePollStatus::SlowDown,
        "expired_token" => DevicePollStatus::Expired,
        "access_denied" => DevicePollStatus::Denied,
        "" => DevicePollStatus::Failed(CompactString::from("网络请求失败")),
        _ => DevicePollStatus::Failed(msg),
    }
}
