//! VRCDS 极简零拷贝 VRChat 协议层
//!
//! 设计目标：
//! 1. 零重型异步运行时依赖（无 tokio / reqwest / hyper / specta / regex）。
//! 2. 流式字段投影：通过自定义 serde 反序列化跳过 VRChat JSON 中的大量冗余字段。
//! 3. 栈内联短字符串：使用 `CompactString` 消除 90% 的用户名与状态短串堆分配。

pub mod auth;
pub mod location;
pub mod models;
pub mod parser;

/// VRChat 官方 API v1 根地址
pub const VRCHAT_API_BASE: &str = "https://api.vrchat.cloud/api/1";

/// VRCDS 合规 User-Agent（VRChat API 要求非默认 User-Agent）
pub const VRCDS_USER_AGENT: &str = "VRCDS/0.1.0 (Nintendo 3DS Homebrew; GPLv3)";

/// 将 VRChat 原始图片/文件 URL 转换为官方 CDN 小尺寸缩略图 URL
///
/// 实测官方 CDN 原生支持 `64` (~4.6KB)、`128` (~12.4KB)、`256` (~33.6KB)：
/// - 玩家圆形头像推荐使用 `64`
/// - 世界封面推荐使用 `128`
/// - 个人主页 Banner 推荐使用 `256`
pub fn to_cdn_thumbnail_url(raw_url: &str, size: u16) -> Option<String> {
    if raw_url.is_empty() {
        return None;
    }
    // 匹配 .../file/file_xxxx/ver/file 或 .../image/file_xxxx/ver/old_size
    let marker = if let Some(idx) = raw_url.find("/file/file_") {
        &raw_url[idx + 6..]
    } else if let Some(idx) = raw_url.find("/image/file_") {
        &raw_url[idx + 7..]
    } else {
        return Some(raw_url.to_string());
    };

    let mut parts = marker.split('/');
    let file_id = parts.next()?;
    let version = parts.next()?;
    if !file_id.starts_with("file_") || version.is_empty() {
        return None;
    }
    Some(format!(
        "{VRCHAT_API_BASE}/image/{file_id}/{version}/{size}"
    ))
}
