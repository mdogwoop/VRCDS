//! 3DS SD 卡二级缓存薄封装（核心 PNG 流式/隔行解码与 8KB Morton4 编解码统一复用跨平台 `vrcds_store::image_codec`）

#![cfg(target_os = "horizon")]

use std::fs;
use std::path::Path;
use std::sync::Once;

pub use vrcds_store::image_codec::{cache_key_hash, decode_png_to_morton4, MORTON4_BYTES};

const CACHE_DIR: &str = "sdmc:/3ds/vrcds/cache";
static CACHE_DIR_ONCE: Once = Once::new();

pub fn load_cached_morton4(url: &str, circle_mask: bool) -> Option<Vec<u8>> {
    let path = format!("{CACHE_DIR}/{}.m4", cache_key_hash(url, circle_mask));
    let data = fs::read(path).ok()?;
    if data.len() == MORTON4_BYTES {
        Some(data)
    } else {
        None
    }
}

pub fn save_cached_morton4(url: &str, circle_mask: bool, morton4: &[u8]) {
    if morton4.len() != MORTON4_BYTES {
        return;
    }
    CACHE_DIR_ONCE.call_once(|| {
        let _ = fs::create_dir_all(Path::new(CACHE_DIR));
    });
    let path = format!("{CACHE_DIR}/{}.m4", cache_key_hash(url, circle_mask));
    let _ = fs::write(path, morton4);
}

/// 一键清除 SD 卡图片缓存目录（返回已清理的 `.m4` 缓存文件数）
pub fn clear_image_cache() -> usize {
    let mut removed = 0usize;
    if let Ok(entries) = fs::read_dir(CACHE_DIR) {
        for entry in entries.flatten() {
            if fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// 统计 SD 卡图片缓存目录当前占用的总字节数
pub fn cache_total_bytes() -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(CACHE_DIR) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

/// 将字节数格式化为易读的 KB / MB 字符串（如 `0 KB`、`336 KB`、`1.4 MB`）
pub fn format_cache_size(bytes: u64) -> String {
    if bytes == 0 {
        String::from("0 KB")
    } else if bytes < 1024 * 1024 {
        let kb = (bytes + 1023) / 1024;
        format!("{kb} KB")
    } else {
        let mb_tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb_tenths / 10, mb_tenths % 10)
    }
}
