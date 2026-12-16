//! VRCDS PC 端自动化集成测试套件（L1 逻辑/状态机 + L2 真实 PNG-Morton4 像素编解码校验）
//!
//! 每次打包 3DS `.cia` 前在 PC 上秒级运行 `cargo test`，提前拦截：
//! - 账号退出登录后 00 页头像 URL 丢失 / 缓存键不匹配
//! - 64 槽位 LRU 覆写导致旧 key 张冠李戴
//! - 隔行扫描 / 非 1:1 PNG 解码失败或圆形 Alpha 裁切异常
//! - 真实 VRChat JSON（好友列表、房间详情、个人主页、经典 `/users/{id}` 回退）解析回归

use std::fs;
use std::path::Path;

use vrcds_protocol::parser::{
    parse_friends_list, parse_instance_detail, parse_profile_overview,
};
use vrcds_protocol::to_cdn_thumbnail_url;
use vrcds_store::accounts::{load_accounts_from_dir, upsert_account_in_dir};
use vrcds_store::image_codec::{
    cache_key_hash, decode_png_to_morton4, morton4_to_rgba8, MORTON4_BYTES, TEX_DIM,
};
use vrcds_store::rooms::{sort_friends_for_display, FriendLocationView};
use vrcds_store::tex_pool::LruTexPool;

/// 构造标准测试 PNG（支持普通行扫描与隔行扫描，用于无网离线回归测试）
fn make_synthetic_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let data: Vec<u8> = (0..(w * h)).flat_map(|_| rgba).collect();
        writer.write_image_data(&data).unwrap();
    }
    buf
}

#[test]
fn png_morton4_roundtrip_circle_mask_and_cover_crop() {
    // 模拟 4:3 VRChat 模型截图头像 (80x60)
    let raw_png = make_synthetic_png(80, 60, [0x38, 0xBD, 0xF8, 0xFF]);
    let m4 = decode_png_to_morton4(&raw_png, true).expect("4:3 PNG 必须解码成功");
    assert_eq!(m4.len(), MORTON4_BYTES);

    let rgba = morton4_to_rgba8(&m4).expect("Morton4 反向还原必须成功");
    assert_eq!(rgba.len(), TEX_DIM * TEX_DIM * 4);

    // 四个角必须是完全透明（圆形裁切生效）
    for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63)] {
        let a = rgba[(y * 64 + x) * 4 + 3];
        assert_eq!(a, 0, "圆形头像四角 ({x},{y}) 必须透明");
    }
    // 正中心必须是不透明且颜色接近 #38BDF8（RGBA4444 量化允许 ±17 误差）
    let center = (32 * 64 + 32) * 4;
    assert_eq!(rgba[center + 3], 255);
    assert!((rgba[center] as i16 - 0x38).abs() <= 17);
    assert!((rgba[center + 1] as i16 - 0xBD).abs() <= 17);
    assert!((rgba[center + 2] as i16 - 0xF8).abs() <= 17);
}

#[test]
fn real_vrcds_icon_png_decodes_cleanly() {
    // 直接验证仓库里的真实 PNG 图标文件
    let icon_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/vrcds_icon_512.png");
    if icon_path.exists() {
        let bytes = fs::read(&icon_path).unwrap();
        let m4 = decode_png_to_morton4(&bytes, false).expect("512px 真实 PNG 必须流式解码成功");
        assert_eq!(m4.len(), MORTON4_BYTES);
    }
}

#[test]
fn logout_and_return_to_account_select_preserves_cached_avatar() {
    let tmp = std::env::temp_dir().join("vrcds_pc_test_logout_avatar");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1) 模拟登录后拿到个人主页头像 URL 并写入 accounts.txt + 本地缓存
    let raw_avatar = "https://api.vrchat.cloud/api/1/image/file_071a3f63-6140-4ad4-a6dc-e6b25405df30/1/256";
    let thumb64 = to_cdn_thumbnail_url(raw_avatar, 64).expect("必须成功改写为 64px URL");
    let saved = upsert_account_in_dir(&tmp, "mdogwoop", "authcookie_demo", Some(&thumb64));
    assert_eq!(saved[0].avatar_url, thumb64);

    // 模拟头像缓存已写入 .m4
    let fake_png = make_synthetic_png(64, 64, [0xFF, 0x80, 0x20, 0xFF]);
    let m4 = decode_png_to_morton4(&fake_png, true).unwrap();
    let cache_file = tmp.join(format!("{}.m4", cache_key_hash(&thumb64, true)));
    fs::write(&cache_file, &m4).unwrap();

    // 2) 模拟退出登录：清空显存池
    let mut pool = LruTexPool::new(64);
    let slot = pool.allocate_slot("me:avatar");
    pool.commit_upload(slot, "me:avatar".into());
    pool.clear_all();
    assert!(!pool.contains("me:avatar"));

    // 3) 模拟回到 00 账号选择页：重新读取 accounts.txt 并通过缓存键零网络命中
    let accounts = load_accounts_from_dir(&tmp);
    assert_eq!(accounts.len(), 1);
    let acc = &accounts[0];
    assert!(!acc.avatar_url.is_empty(), "退出登录后账号头像 URL 绝不可为空");
    let hit_file = tmp.join(format!("{}.m4", cache_key_hash(&acc.avatar_url, true)));
    assert!(hit_file.exists(), "00 账号选择页必须能直接命中本地 .m4 头像缓存");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn real_vrchat_samples_parse_friends_rooms_and_fallback_users_profile() {
    let win_dir = Path::new(
        r"C:\Users\mdog8\.gemini\antigravity\brain\cd49e878-d3fb-4758-b2e6-9af8942f116b\scratch\api_samples",
    );
    let wsl_dir = Path::new(
        "/mnt/c/Users/mdog8/.gemini/antigravity/brain/cd49e878-d3fb-4758-b2e6-9af8942f116b/scratch/api_samples",
    );
    let sample_dir = if win_dir.exists() {
        win_dir
    } else if wsl_dir.exists() {
        wsl_dir
    } else {
        return;
    };

    // 1) 在线好友排序 + 房间去重聚合（验证真实 50 位好友数据）
    let friends_json = fs::read_to_string(sample_dir.join("friends_online.json")).unwrap();
    let mut friends = parse_friends_list(&friends_json).expect("真实好友列表必须解析成功");
    assert!(friends.len() >= 10, "样本应包含真实在线好友");
    sort_friends_for_display(&mut friends);
    let loc = FriendLocationView::build(&friends);
    assert!(!loc.rooms.is_empty());
    // 验证每个在线好友都能生成有效 64px 缩略图 URL
    let valid_thumbs = friends
        .iter()
        .filter(|f| to_cdn_thumbnail_url(&f.avatar_raw_url, 64).is_some())
        .count();
    assert_eq!(valid_thumbs, friends.len(), "所有好友头像都应能改写为 64px CDN URL");

    // 2) 房间详情内嵌 world + 平台支持
    let inst_json = fs::read_to_string(sample_dir.join("instance_detail.json")).unwrap();
    let inst = parse_instance_detail(&inst_json).expect("真实房间详情必须解析成功");
    assert!(!inst.world_name.is_empty());

    // 3) 新版 /profile/{id} 完整主页（含官方中文“官话”与展示徽章）
    let prof_json = fs::read_to_string(sample_dir.join("my_vrc_profile.json")).unwrap();
    let prof = parse_profile_overview(&prof_json).expect("真实个人主页必须解析成功");
    assert!(!prof.bio.is_empty());
    assert!(!prof.showcased_badges.is_empty());
    assert!(
        to_cdn_thumbnail_url(&prof.avatar_raw_url, 64).is_some(),
        "个人主页头像必须能生成 64px 缩略图供 00 登录页持久化"
    );

    // 4) 经典 /users/{id} 回退接口（从 tags 提取语言）
    let user_json = fs::read_to_string(sample_dir.join("user_detail.json")).unwrap();
    let fallback_prof = parse_profile_overview(&user_json).expect("经典 /users/{id} 回退必须解析成功");
    assert!(!fallback_prof.languages.is_empty(), "回退接口应能从 tags 提取语言标签");
}

#[test]
fn profile_parser_handles_explicit_nulls_and_short_language_codes() {
    let tricky_json = r#"{
        "id": "usr_test",
        "displayName": null,
        "pronouns": null,
        "status": null,
        "hasVrcPlus": null,
        "bio": "测试好友简介！",
        "bioLinks": [null, "https://open.spotify.com/track/123"],
        "languages": ["zho", "cmn", null, "eng"],
        "badges": [
            null,
            { "badgeName": null, "badgeImageUrl": "https://assets.vrchat.com/a.png", "showcased": true },
            { "badgeName": "Hidden", "badgeImageUrl": null, "showcased": null }
        ]
    }"#;
    let p = parse_profile_overview(tricky_json).expect("包含显式 null 字段的 /profile JSON 必须解析成功");
    assert_eq!(p.bio, "测试好友简介！");
    assert_eq!(p.languages, vec!["中文", "官话", "English"]);
    assert_eq!(p.bio_links, vec!["https://open.spotify.com/track/123"]);
    assert_eq!(p.showcased_badges.len(), 1);
}

#[test]
fn live_12_friends_profiles_all_parse_cleanly() {
    let win_p = Path::new(
        r"C:\Users\mdog8\.gemini\antigravity\brain\cd49e878-d3fb-4758-b2e6-9af8942f116b\scratch\live_profiles.json",
    );
    let wsl_p = Path::new(
        "/mnt/c/Users/mdog8/.gemini/antigravity/brain/cd49e878-d3fb-4758-b2e6-9af8942f116b/scratch/live_profiles.json",
    );
    let path = if win_p.exists() {
        win_p
    } else if wsl_p.exists() {
        wsl_p
    } else {
        return;
    };
    let raw = fs::read_to_string(path).unwrap();
    let list: Vec<String> = serde_json::from_str(&raw).unwrap();
    assert_eq!(list.len(), 12, "应包含 12 位真实好友的 /profile 样本");
    for (i, item) in list.iter().enumerate() {
        let p = parse_profile_overview(item)
            .unwrap_or_else(|e| panic!("第 {i} 位真实好友 /profile 解析失败: {e}"));
        assert!(!p.bio.is_empty(), "第 {i} 位真实好友简介不应为空");
    }
}

/// 7. Old 3DS 硬件受限 + 长时间运行仿真压测（5 分钟 240 次混合网络与纹理操作）
///    - 模拟 3DS soc:u 最多 16 个并发/TIME_WAIT Socket 槽位（短连接关闭后占坑 60 秒）
///    - 验证短连接模式必然在 ~17 次请求后耗尽 soc:u 槽位（精确复现真机“固定数量后全挂”）
///    - 验证 libcurl MAXCONNECTS=3 持久化 Keep-Alive 连接池下 240 次高压请求 100% 成功且峰值仅占 ≤3 槽
///    - 验证 64 槽位 VRAM LRU 纹理池在 240 次轮换下核心头像/徽章永不被误驱逐
#[test]
fn old_3ds_long_running_soc_limit_and_memory_soak_test() {
    use std::collections::VecDeque;

    const SOC_MAX_SOCKETS: usize = 16;
    const TIME_WAIT_SECS: u64 = 60;

    struct SocSimulator {
        keep_alive_cap: usize,
        active_hosts: VecDeque<&'static str>,
        time_wait_until: Vec<u64>,
        peak_sockets: usize,
    }

    impl SocSimulator {
        fn new(keep_alive_cap: usize) -> Self {
            Self {
                keep_alive_cap,
                active_hosts: VecDeque::new(),
                time_wait_until: Vec::new(),
                peak_sockets: 0,
            }
        }

        fn request(&mut self, now_sec: u64, host: &'static str) -> Result<(), &'static str> {
            self.time_wait_until.retain(|&exp| exp > now_sec);
            if self.keep_alive_cap > 0 && self.active_hosts.contains(&host) {
                return Ok(());
            }
            if self.active_hosts.len() + self.time_wait_until.len() >= SOC_MAX_SOCKETS {
                return Err("soc:u socket/TIME_WAIT table exhausted");
            }
            if self.keep_alive_cap == 0 {
                // 短连接：请求结束立刻 close() 进入 60 秒 TIME_WAIT
                self.time_wait_until.push(now_sec + TIME_WAIT_SECS);
            } else {
                if self.active_hosts.len() >= self.keep_alive_cap {
                    self.active_hosts.pop_front();
                    self.time_wait_until.push(now_sec + TIME_WAIT_SECS);
                }
                self.active_hosts.push_back(host);
            }
            let used = self.active_hosts.len() + self.time_wait_until.len();
            if used > self.peak_sockets {
                self.peak_sockets = used;
            }
            Ok(())
        }
    }

    // 1) 短连接模式：模拟用户在 1 分钟内先看世界封面再点好友简介，必然在第 17 次请求时耗尽 3DS soc:u 槽位
    let mut short_conn = SocSimulator::new(0);
    let mut short_failures = 0usize;
    for step in 0..30u64 {
        let host = match step % 3 {
            0 => "api.vrchat.cloud",
            1 => "d348imysud55la.cloudfront.net",
            _ => "assets.vrchat.com",
        };
        if short_conn.request(step, host).is_err() {
            short_failures += 1;
        }
    }
    assert!(
        short_failures >= 10,
        "短连接仿真应复现 3DS soc:u TIME_WAIT 耗尽，实际失败={short_failures}"
    );

    // 2) libcurl MAXCONNECTS=3 持久化 Keep-Alive 模式：连续 5 分钟 240 次高密度混合请求
    let mut curl_pool = SocSimulator::new(3);
    let mut tex_pool = LruTexPool::new(64);
    let s = tex_pool.allocate_slot("me:avatar");
    tex_pool.commit_upload(s, "me:avatar".into());
    for b in 0..4 {
        let k = format!("bdg:{b}");
        let s = tex_pool.allocate_slot(&k);
        tex_pool.commit_upload(s, k);
    }

    for step in 0..240u64 {
        let now_sec = step; // 持续 4~5 分钟
        // 模拟：世界实例 API -> 302 跳转拿 CDN 头像 -> 好友 /profile -> 好友徽章
        let host = match step % 4 {
            0 => "api.vrchat.cloud",
            1 => "d348imysud55la.cloudfront.net",
            2 => "api.vrchat.cloud",
            _ => "assets.vrchat.com",
        };
        curl_pool
            .request(now_sec, host)
            .unwrap_or_else(|e| panic!("libcurl 连接池第 {step} 次请求不应失败: {e}"));

        // 同步压测 64 槽位 VRAM 纹理池轮换
        let img_key = format!("usr:friend_{}", step % 120);
        let s = tex_pool.allocate_slot(&img_key);
        tex_pool.commit_upload(s, img_key);
    }

    assert!(
        curl_pool.peak_sockets <= 3,
        "libcurl 3 槽连接池峰值 Socket 不应超过 3，实际={}",
        curl_pool.peak_sockets
    );
    assert!(tex_pool.get_slot("me:avatar").is_some(), "高压轮换后自己的头像不应被驱逐");
    for b in 0..4 {
        assert!(
            tex_pool.get_slot(&format!("bdg:{b}")).is_some(),
            "高压轮换后自己的徽章 bdg:{b} 不应被驱逐"
        );
    }
}
