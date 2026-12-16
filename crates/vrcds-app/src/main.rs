//! VRCDS — Nintendo 3DS VRChat 伴侣程序主入口
//!
//! 已完整实装：
//! - 全页面 Circle Pad 模拟摇杆支持（死区 + 模拟速度丝滑滚动 + 选项切换）与 D-Pad / 触控共存
//! - 00 · 多账号选择页（有保存账号默认进入）+ 01 · 扫码/账号密码 2FA 登录页（含胶囊返回）
//! - 02 · 在玩（好友世界列表 320px 贯通 + 真实世界封面 + 国旗 + 重叠圆形头像）
//! - 03 · 好友列表（非私人房 -> 私人房 -> 网页端排序 + 320px 贯通 + 真实圆形头像）+ 03b 好友详情返回
//! - 04 · 通知中心（v1+v2 多类型 + ✓/✕/🗑 图标操作）
//! - 05 / 06 · 我的页面（空心/实心双态 + 真实透明徽章 + 社交链接点击扫码 + 铅笔改状态 + 底部设置/退出登录）

#[cfg(target_os = "horizon")]
mod i18n;
#[cfg(target_os = "horizon")]
mod images;
#[cfg(target_os = "horizon")]
mod licenses;
#[cfg(target_os = "horizon")]
mod net;
#[cfg(target_os = "horizon")]
mod render;

#[cfg(target_os = "horizon")]
fn main() {
    use std::collections::{HashMap, HashSet};

    use ctru::prelude::*;
    use ctru::services::soc::Soc;
    use qrcode::QrCode;
    use vrcds_protocol::models::{
        CurrentUserBrief, FriendFavoritesData, FriendSummary, InstanceSummary, NotificationItem,
        ProfileOverview, UserStatus,
    };
    use vrcds_protocol::to_cdn_thumbnail_url;
    use vrcds_store::rooms::FriendLocationView;
    use vrcds_store::scroll::{DualScreenScroll, BOTTOM_LIST_VIEWPORT_H};
    use vrcds_ui_c2d::{theme, C2dRenderer};

    use crate::images::{clear_image_cache, format_cache_size};
    use crate::i18n::ui_text;
    use crate::licenses::OPEN_SOURCE_LICENSES;
    use crate::net::{
        load_app_lang, load_saved_accounts, save_app_lang, spawn_net_worker, upsert_saved_account,
        AppLang, NetCmd, NetEvent, NetImageReq, SavedAccount,
    };
    use crate::render::{
        draw_qr_center, draw_unified_profile_top, render_account_select, render_edit_status,
        render_friend_detail_bottom, render_friends_tab, render_group_friends, render_licenses,
        render_my_tab, render_notifications_tab, render_password_login, render_room_detail,
        render_rooms_tab, render_settings, FRIEND_ITEM_STRIDE, NOTIF_ITEM_STRIDE, ROOM_ITEM_STRIDE,
    };

    fn prompt_keyboard(
        c2d: &C2dRenderer,
        numpad: bool,
        hint: &str,
        password: bool,
    ) -> Option<String> {
        c2d.swkbd_input(numpad, hint, password)
    }

    let apt = Apt::new().expect("初始化 APT 失败");
    let mut hid = Hid::new().expect("初始化 HID 失败");
    let _gfx = Gfx::new().expect("初始化 GFX 失败");
    let _soc = Soc::new().expect("初始化 Wi-Fi SOC 网络服务失败");
    vrcds_net_3ds::reset_network_abort();
    let c2d = C2dRenderer::init().expect("初始化 citro2d 渲染器失败");

    let (cmd_tx, evt_rx, net_handle, worker_done) = spawn_net_worker();

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ReturnTarget {
        MainTabs,
        RoomDetail(usize),
        GroupFriends { is_private: bool },
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum AppMode {
        AccountSelect,
        QrLogin,
        PasswordLogin,
        MainTabs,
        RoomDetail(usize),
        GroupFriends { is_private: bool },
        FriendDetail { idx: usize, is_offline: bool, ret: ReturnTarget },
        EditStatus,
        Settings,
        Licenses,
    }

    let mut app_lang: AppLang = load_app_lang();
    let _ = cmd_tx.send(NetCmd::SetLang(app_lang));
    let mut saved_accounts: Vec<SavedAccount> = load_saved_accounts(app_lang);
    let mut account_selected: usize = 0;

    let mut mode = if saved_accounts.is_empty() {
        AppMode::QrLogin
    } else {
        AppMode::AccountSelect
    };
    let mut active_tab: usize = 0;
    let mut auth_cookie: Option<String> = None;
    let mut qr_code: Option<QrCode> = None;
    let mut status_msg = ui_text(app_lang).qr_status_requesting.to_string();
    let mut login_selected_btn: usize = 0;

    let mut friends: Vec<FriendSummary> = Vec::new();
    let mut offline_friends: Vec<FriendSummary> = Vec::new();
    let mut offline_loaded: bool = false;
    let mut favorites = FriendFavoritesData::default();
    let mut friend_cat: usize = 0; // 0=在线, 1=离线, 2/3/4=收藏分组 0/1/2
    let mut pwd_username = String::new();
    let mut pwd_password = String::new();
    let mut pwd_selected_btn: usize = 0;
    let mut edit_status_val: UserStatus = UserStatus::Active;
    let mut edit_status_desc = String::new();
    let mut settings_toast = String::new();
    let mut settings_cache_label = String::from("0 KB");
    let mut license_selected: usize = 0;
    let mut license_scroll_y: i32 = 0;
    let mut license_max_scroll: i32 = 0;
    let mut loc_view = FriendLocationView::default();
    let mut instances: HashMap<String, InstanceSummary> = HashMap::new();
    let mut notifs: Vec<NotificationItem> = Vec::new();
    let mut notif_selected: usize = 0;

    let mut my_brief: Option<CurrentUserBrief> = None;
    let mut my_profile: Option<ProfileOverview> = None;
    let mut friend_profiles: HashMap<String, ProfileOverview> = HashMap::new();
    let mut friend_profile_failed: HashSet<String> = HashSet::new();
    let mut link_qr: Option<(QrCode, String)> = None;

    // 0..63 为动态 LRU PICA200 纹理池；64..79 为内置常驻图标槽位（App Logo + 11 枚社交平台图标）
    const MAX_TEX_SLOTS: usize = 64;
    let mut tex_map: HashMap<String, u32> = HashMap::new();
    let mut failed_imgs: HashSet<String> = HashSet::new();
    let mut slot_owner: Vec<Option<String>> = vec![None; MAX_TEX_SLOTS];
    let mut slot_lru: Vec<u64> = vec![0; MAX_TEX_SLOTS];
    let mut lru_tick: u64 = 1;

    const STATIC_ICONS: &[(&str, u32, &[u8])] = &[
        ("app:logo", 64, include_bytes!("../../../assets/vrcds_logo_64.m4")),
        ("soc:discord", 65, include_bytes!("../../../assets/social/discord.m4")),
        ("soc:steam", 66, include_bytes!("../../../assets/social/steam.m4")),
        ("soc:spotify", 67, include_bytes!("../../../assets/social/spotify.m4")),
        ("soc:x", 68, include_bytes!("../../../assets/social/x.m4")),
        ("soc:youtube", 69, include_bytes!("../../../assets/social/youtube.m4")),
        ("soc:booth", 70, include_bytes!("../../../assets/social/booth.m4")),
        ("soc:github", 71, include_bytes!("../../../assets/social/github.m4")),
        ("soc:niconico", 72, include_bytes!("../../../assets/social/niconico.m4")),
        ("soc:bilibili", 73, include_bytes!("../../../assets/social/bilibili.m4")),
        ("soc:bluesky", 74, include_bytes!("../../../assets/social/bluesky.m4")),
        ("soc:link", 75, include_bytes!("../../../assets/social/link.m4")),
    ];
    for &(key, slot, bytes) in STATIC_ICONS {
        if c2d.upload_tex_morton4(slot, 64, 64, bytes) {
            tex_map.insert(String::from(key), slot);
        }
    }
    let mut last_vp_inst_keys: Vec<String> = Vec::new();
    let mut last_vp_img_keys: Vec<String> = Vec::new();

    let mut rooms_scroll = DualScreenScroll::new(0);
    let mut friends_scroll = DualScreenScroll::new(0);
    let mut my_scroll_y: i32 = 0;
    let mut my_max_scroll: i32 = 60;
    let mut my_bio_expanded: bool = false;
    let mut my_bio_toggle_y: Option<f32> = None;
    let mut my_links_y: f32 = 112.0;

    let mut detail_scroll_y: i32 = 0;
    let mut detail_max_scroll: i32 = 0;
    let mut detail_selected: usize = 0;
    let mut friend_bio_expanded: bool = false;
    let mut friend_bio_toggle_y: Option<f32> = None;
    let mut room_toast = String::new();

    let mut last_touch_y: Option<u16> = None;
    let mut touch_drag_dist: i32 = 0;
    let mut touch_down_pos: Option<(u16, u16)> = None;

    if mode == AppMode::QrLogin {
        let _ = cmd_tx.send(NetCmd::StartDeviceLogin);
    }

    let queue_image = |key: String, url: String, cookie: &str, circle_mask: bool| {
        if url.is_empty() {
            return;
        }
        let _ = cmd_tx.send(NetCmd::FetchImage(NetImageReq {
            key,
            url,
            cookie: cookie.to_string(),
            circle_mask,
        }));
    };

    // 发送 P0 用户主动操作：立刻抢占打断后台 P2 图片下载（≤50ms 腾出网络线程），保证简介/操作秒级响应
    let send_p0 = |cmd: NetCmd| {
        vrcds_net_3ds::cancel_p2_download();
        let _ = cmd_tx.send(cmd);
    };

    while apt.main_loop() {
        // 1) 消费后台网络与图片解码事件
        while let Ok(evt) = evt_rx.try_recv() {
            match evt {
                NetEvent::QrReady { url } => {
                    qr_code = QrCode::new(url.as_bytes()).ok();
                    if mode == AppMode::QrLogin {
                        status_msg = ui_text(app_lang).qr_status_scan_hint.to_string();
                    }
                }
                NetEvent::TwoFactorRequired { cookie, is_email_otp } => {
                    let ui = ui_text(app_lang);
                    let hint = if is_email_otp { ui.kb_email_2fa } else { ui.kb_totp_2fa };
                    if let Some(code) = prompt_keyboard(&c2d, true, hint, false) {
                        status_msg = ui.status_verifying_2fa.to_string();
                        let _ = cmd_tx.send(NetCmd::VerifyTwoFactor { cookie, code, is_email_otp });
                    }
                }
                NetEvent::LoginApproved { auth_cookie: cookie } => {
                    auth_cookie = Some(cookie.clone());
                    mode = AppMode::MainTabs;
                    active_tab = 0;
                    status_msg = ui_text(app_lang).status_syncing.to_string();
                    let _ = cmd_tx.send(NetCmd::RefreshAll(cookie));
                }
                NetEvent::FriendsLoaded(list) => {
                    loc_view = FriendLocationView::build(&list);
                    let r_h = (loc_view.rooms.len() as i32) * ROOM_ITEM_STRIDE + 100;
                    rooms_scroll = DualScreenScroll::new(r_h);
                    if friend_cat == 0 {
                        let f_h = (list.len() as i32) * FRIEND_ITEM_STRIDE + 48;
                        friends_scroll = DualScreenScroll::new(f_h);
                    }
                    // 防止刷新列表后详情页下标越界导致跳过绘制黑屏
                    match mode {
                        AppMode::RoomDetail(ri) if ri >= loc_view.rooms.len() => {
                            mode = AppMode::MainTabs;
                        }
                        AppMode::FriendDetail { idx, is_offline: false, .. } if idx >= list.len() => {
                            mode = AppMode::MainTabs;
                        }
                        _ => {}
                    }
                    friends = list;
                    status_msg.clear();
                }
                NetEvent::OfflineFriendsLoaded(list) => {
                    offline_loaded = true;
                    offline_friends = list;
                    if friend_cat == 1 {
                        let prev_y = friends_scroll.scroll_y;
                        let f_h = (offline_friends.len() as i32) * FRIEND_ITEM_STRIDE + 48;
                        friends_scroll = DualScreenScroll::new(f_h);
                        friends_scroll.scroll_by(prev_y);
                    } else if friend_cat >= 2 {
                        let prev_y = friends_scroll.scroll_y;
                        let ids = &favorites.group_user_ids[friend_cat - 2];
                        let cnt = friends.iter().filter(|f| ids.contains(&f.id)).count()
                            + offline_friends.iter().filter(|f| ids.contains(&f.id)).count();
                        friends_scroll = DualScreenScroll::new((cnt as i32) * FRIEND_ITEM_STRIDE + 48);
                        friends_scroll.scroll_by(prev_y);
                    }
                }
                NetEvent::FavoritesLoaded(fav) => {
                    favorites = fav;
                }
                NetEvent::CacheSizeReady(bytes) => {
                    settings_cache_label = format_cache_size(bytes);
                }
                NetEvent::InstanceLoaded(inst) => {
                    instances.insert(inst.location.clone(), inst);
                }
                NetEvent::MyDataLoaded { brief, profile } => {
                    if let Some(ref c) = auth_cookie {
                        let av_thumb = profile
                            .as_ref()
                            .and_then(|p| to_cdn_thumbnail_url(&p.avatar_raw_url, 64));
                        saved_accounts = upsert_saved_account(
                            &brief.display_name,
                            c,
                            av_thumb.as_deref(),
                            app_lang,
                        );
                        if let Some(ref p) = profile {
                            if let Some(av) = av_thumb {
                                queue_image("me:avatar".into(), av.clone(), c, true);
                                queue_image(format!("acc:{}", brief.display_name), av, c, true);
                            }
                            for (i, b) in p.showcased_badges.iter().take(4).enumerate() {
                                queue_image(format!("bdg:{i}"), b.image_url.clone(), c, false);
                            }
                        }
                    }
                    my_brief = Some(brief);
                    if profile.is_some() {
                        my_profile = profile;
                    }
                }
                NetEvent::FriendProfileLoaded(prof) => {
                    if let Some(ref c) = auth_cookie {
                        for (i, b) in prof.showcased_badges.iter().take(4).enumerate() {
                            queue_image(format!("fbdg:{}:{i}", prof.id), b.image_url.clone(), c, false);
                        }
                    }
                    friend_profile_failed.remove(prof.id.as_str());
                    friend_profiles.insert(prof.id.to_string(), prof);
                }
                NetEvent::FriendProfileFailed(uid) => {
                    friend_profile_failed.insert(uid);
                }
                NetEvent::NotificationsLoaded(list) => {
                    notifs = list;
                    if notif_selected >= notifs.len() && !notifs.is_empty() {
                        notif_selected = notifs.len() - 1;
                    }
                }
                NetEvent::NotificationRemoved(id) => {
                    notifs.retain(|n| n.id.as_str() != id);
                    if notif_selected >= notifs.len() && !notifs.is_empty() {
                        notif_selected = notifs.len() - 1;
                    }
                }
                NetEvent::StatusUpdated { status, description } => {
                    if let Some(ref mut b) = my_brief {
                        b.status = UserStatus::from_api_str(&status);
                        b.status_description = description.into();
                    }
                }
                NetEvent::ImageReady { key, morton4 } => {
                    lru_tick = lru_tick.wrapping_add(1);
                    let slot = if let Some(&existing) = tex_map.get(&key) {
                        existing as usize
                    } else if let Some(free_idx) = slot_owner.iter().position(|o| o.is_none()) {
                        free_idx
                    } else {
                        // 淘汰最久未使用的非核心常驻槽位（优先保护自己的头像、徽章与账号头像）
                        let mut victim = 0usize;
                        let mut best_score = u64::MAX;
                        for i in 0..MAX_TEX_SLOTS {
                            let is_pinned = slot_owner[i]
                                .as_deref()
                                .map(|k| k == "app:logo" || k == "me:avatar" || k.starts_with("bdg:") || k.starts_with("acc:"))
                                .unwrap_or(false);
                            let score = if is_pinned {
                                slot_lru[i].saturating_add(1 << 40)
                            } else {
                                slot_lru[i]
                            };
                            if score < best_score {
                                best_score = score;
                                victim = i;
                            }
                        }
                        if let Some(old_key) = slot_owner[victim].take() {
                            tex_map.remove(&old_key);
                        }
                        victim
                    };
                    if c2d.upload_tex_morton4(slot as u32, 64, 64, &morton4) {
                        slot_owner[slot] = Some(key.clone());
                        slot_lru[slot] = lru_tick;
                        failed_imgs.remove(&key);
                        tex_map.insert(key, slot as u32);
                    }
                }
                NetEvent::ImageFailed(key) => {
                    failed_imgs.insert(key);
                }
                NetEvent::Toast(msg) => {
                    room_toast = msg;
                }
                NetEvent::SessionExpired => {
                    auth_cookie = None;
                    mode = AppMode::QrLogin;
                    qr_code = None;
                    status_msg = ui_text(app_lang).qr_status_session_expired.to_string();
                    let _ = cmd_tx.send(NetCmd::StartDeviceLogin);
                }
                NetEvent::Error(e) => {
                    status_msg = e;
                }
            }
        }

        // 2) 采集按键、Circle Pad 模拟摇杆与触摸屏输入
        hid.scan_input();
        let down = hid.keys_down();
        let held = hid.keys_held();
        let up = hid.keys_up();

        if down.contains(KeyPad::START) {
            break;
        }

        // 统一“上/下”单次触发（兼容十字键 D-Pad 与 摇杆 C-Pad！）
        let nav_up_down = down.contains(KeyPad::DPAD_UP) || down.contains(KeyPad::CPAD_UP);
        let nav_down_down = down.contains(KeyPad::DPAD_DOWN) || down.contains(KeyPad::CPAD_DOWN);

        // 统一模拟滚动增量（十字键定速 6px/帧 + Circle Pad 模拟速度 2~11px/帧！）
        let mut stick_scroll_dy: i32 = 0;
        let (_, cpad_y) = hid.circlepad_position();
        if cpad_y.abs() > 24 {
            // 3DS 摇杆向上为正 y、向下为负 y；向下推应增大 scroll_y（内容向上滚）
            stick_scroll_dy = -(cpad_y as i32) / 14;
        } else if held.contains(KeyPad::DPAD_DOWN) || held.contains(KeyPad::CPAD_DOWN) {
            stick_scroll_dy = 6;
        } else if held.contains(KeyPad::DPAD_UP) || held.contains(KeyPad::CPAD_UP) {
            stick_scroll_dy = -6;
        }

        if down.contains(KeyPad::TOUCH) {
            let pos = hid.touch_position();
            touch_down_pos = Some(pos);
            last_touch_y = Some(pos.1);
            touch_drag_dist = 0;
        } else if held.contains(KeyPad::TOUCH) {
            let (_, ty) = hid.touch_position();
            if let Some(prev_y) = last_touch_y {
                let dy = (prev_y as i32) - (ty as i32);
                touch_drag_dist += dy.abs();
                match mode {
                    AppMode::MainTabs => match active_tab {
                        0 => rooms_scroll.scroll_by(dy),
                        1 => friends_scroll.scroll_by(dy),
                        3 => my_scroll_y = (my_scroll_y + dy).clamp(0, my_max_scroll),
                        _ => {}
                    },
                    AppMode::RoomDetail(_) | AppMode::GroupFriends { .. } | AppMode::FriendDetail { .. } => {
                        detail_scroll_y = (detail_scroll_y + dy).clamp(0, detail_max_scroll);
                    }
                    _ => {}
                }
            }
            last_touch_y = Some(ty);
        }

        let tap_pos = if up.contains(KeyPad::TOUCH) {
            last_touch_y = None;
            let p = touch_down_pos.take();
            if touch_drag_dist < 10 { p } else { None }
        } else {
            None
        };

        // 3) 页面交互路由
        match mode {
            AppMode::AccountSelect => {
                let max_idx = saved_accounts.len(); // 最后一项是 "+ 添加新账号"
                if nav_up_down {
                    account_selected = if account_selected == 0 { max_idx } else { account_selected - 1 };
                }
                if nav_down_down {
                    account_selected = if account_selected >= max_idx { 0 } else { account_selected + 1 };
                }
                let mut trigger = down.contains(KeyPad::A);
                if let Some((tx, ty)) = tap_pos {
                    if ty >= 190 && (80..=240).contains(&tx) {
                        account_selected = max_idx;
                        trigger = true;
                    } else if ty >= 36 && ty < 185 {
                        let idx = ((ty - 36) / 48) as usize;
                        if idx < saved_accounts.len() {
                            account_selected = idx;
                            trigger = true;
                        }
                    }
                }
                if trigger {
                    if account_selected < saved_accounts.len() {
                        let cookie = saved_accounts[account_selected].auth_cookie.clone();
                        auth_cookie = Some(cookie.clone());
                        mode = AppMode::MainTabs;
                        active_tab = 0;
                        status_msg = ui_text(app_lang).loading.to_string();
                        let _ = cmd_tx.send(NetCmd::RefreshAll(cookie));
                    } else {
                        mode = AppMode::QrLogin;
                        qr_code = None;
                        status_msg = ui_text(app_lang).qr_status_requesting.to_string();
                        let _ = cmd_tx.send(NetCmd::StartDeviceLogin);
                    }
                }
            }
            AppMode::QrLogin => {
                if nav_up_down || nav_down_down {
                    login_selected_btn = 1 - login_selected_btn;
                }
                if down.contains(KeyPad::B) && !saved_accounts.is_empty() {
                    let _ = cmd_tx.send(NetCmd::CancelDeviceLogin);
                    mode = AppMode::AccountSelect;
                }
                let mut trigger = down.contains(KeyPad::A);
                if let Some((tx, ty)) = tap_pos {
                    if !saved_accounts.is_empty() && ty >= 186 && (110..=210).contains(&tx) {
                        let _ = cmd_tx.send(NetCmd::CancelDeviceLogin);
                        mode = AppMode::AccountSelect;
                    } else if (24..=296).contains(&tx) {
                        if (58..=104).contains(&ty) {
                            login_selected_btn = 0;
                            trigger = true;
                        } else if (118..=164).contains(&ty) {
                            login_selected_btn = 1;
                            trigger = true;
                        }
                    }
                }
                if trigger {
                    if login_selected_btn == 0 {
                        qr_code = None;
                        status_msg = ui_text(app_lang).qr_status_regenerating.to_string();
                        let _ = cmd_tx.send(NetCmd::StartDeviceLogin);
                    } else {
                        let _ = cmd_tx.send(NetCmd::CancelDeviceLogin);
                        pwd_selected_btn = 0;
                        status_msg.clear();
                        mode = AppMode::PasswordLogin;
                    }
                }
            }
            AppMode::PasswordLogin => {
                if nav_up_down {
                    pwd_selected_btn = if pwd_selected_btn == 0 { 2 } else { pwd_selected_btn - 1 };
                }
                if nav_down_down {
                    pwd_selected_btn = (pwd_selected_btn + 1) % 3;
                }
                if down.contains(KeyPad::B) {
                    qr_code = None;
                    status_msg = ui_text(app_lang).qr_status_requesting.to_string();
                    mode = AppMode::QrLogin;
                    let _ = cmd_tx.send(NetCmd::StartDeviceLogin);
                }
                let mut trigger = down.contains(KeyPad::A);
                if let Some((tx, ty)) = tap_pos {
                    if ty >= 190 && (90..=230).contains(&tx) {
                        qr_code = None;
                        status_msg = ui_text(app_lang).qr_status_requesting.to_string();
                        mode = AppMode::QrLogin;
                        let _ = cmd_tx.send(NetCmd::StartDeviceLogin);
                    } else if (20..=300).contains(&tx) {
                        if (18..=58).contains(&ty) {
                            pwd_selected_btn = 0;
                            trigger = true;
                        } else if (68..=108).contains(&ty) {
                            pwd_selected_btn = 1;
                            trigger = true;
                        } else if (122..=164).contains(&ty) {
                            pwd_selected_btn = 2;
                            trigger = true;
                        }
                    }
                }
                if trigger {
                    match pwd_selected_btn {
                        0 => {
                            if let Some(u) = prompt_keyboard(&c2d, false, ui_text(app_lang).kb_username, false) {
                                pwd_username = u;
                            }
                        }
                        1 => {
                            if let Some(p) = prompt_keyboard(&c2d, false, ui_text(app_lang).kb_password, true) {
                                pwd_password = p;
                            }
                        }
                        _ => {
                            if pwd_username.is_empty() || pwd_password.is_empty() {
                                status_msg = ui_text(app_lang).status_enter_credentials.to_string();
                            } else {
                                status_msg = ui_text(app_lang).status_verifying_credentials.to_string();
                                send_p0(NetCmd::LoginBasic {
                                    username: pwd_username.clone(),
                                    password: pwd_password.clone(),
                                });
                            }
                        }
                    }
                }
            }
            AppMode::EditStatus => {
                let status_cycle = [
                    UserStatus::JoinMe,
                    UserStatus::Active,
                    UserStatus::AskMe,
                    UserStatus::Busy,
                ];
                let cur_i = status_cycle.iter().position(|&s| s == edit_status_val).unwrap_or(1);
                if nav_up_down {
                    edit_status_val = status_cycle[(cur_i + 3) % 4];
                }
                if nav_down_down {
                    edit_status_val = status_cycle[(cur_i + 1) % 4];
                }
                if down.contains(KeyPad::B) {
                    mode = AppMode::MainTabs;
                } else if let Some((tx, ty)) = tap_pos {
                    if ty >= 194 {
                        if tx <= 156 {
                            // ‹ 取消
                            mode = AppMode::MainTabs;
                        } else {
                            // 保存更改
                            if let (Some(ref c), Some(ref b)) = (&auth_cookie, &my_brief) {
                                let st_str = match edit_status_val {
                                    UserStatus::JoinMe => "join me",
                                    UserStatus::Active => "active",
                                    UserStatus::AskMe => "ask me",
                                    UserStatus::Busy => "busy",
                                    UserStatus::Offline => "active",
                                };
                                send_p0(NetCmd::UpdateMyStatus {
                                    cookie: c.clone(),
                                    user_id: b.id.to_string(),
                                    status: st_str.to_string(),
                                    status_description: edit_status_desc.clone(),
                                });
                            }
                            mode = AppMode::MainTabs;
                        }
                    } else if (12..=140).contains(&tx) && (36..=188).contains(&ty) {
                        let idx = ((ty - 36) / 38).min(3) as usize;
                        edit_status_val = status_cycle[idx];
                    } else if (150..=308).contains(&tx) && (36..=184).contains(&ty) {
                        if let Some(new_desc) = prompt_keyboard(&c2d, false, ui_text(app_lang).kb_status_desc, false) {
                            edit_status_desc = new_desc;
                        }
                    }
                }
            }
            AppMode::Settings => {
                if down.contains(KeyPad::B) {
                    settings_toast.clear();
                    mode = AppMode::MainTabs;
                } else if let Some((tx, ty)) = tap_pos {
                    if ty >= 200 && (100..=220).contains(&tx) {
                        settings_toast.clear();
                        mode = AppMode::MainTabs;
                    } else if (42..=65).contains(&ty) {
                        let new_lang = if tx < 160 { AppLang::ZhCn } else { AppLang::ZhTw };
                        app_lang = new_lang;
                        save_app_lang(app_lang);
                        send_p0(NetCmd::SetLang(app_lang));
                        settings_toast = ui_text(app_lang).toast_lang_changed.to_string();
                    } else if (70..=94).contains(&ty) {
                        let new_lang = if tx < 160 { AppLang::En } else { AppLang::Ja };
                        app_lang = new_lang;
                        save_app_lang(app_lang);
                        send_p0(NetCmd::SetLang(app_lang));
                        settings_toast = ui_text(app_lang).toast_lang_changed.to_string();
                    } else if (112..=148).contains(&ty) && (14..=306).contains(&tx) {
                        let n = clear_image_cache();
                        tex_map.clear();
                        failed_imgs.clear();
                        for o in &mut slot_owner {
                            *o = None;
                        }
                        if c2d.upload_tex_morton4(64, 64, 64, STATIC_ICONS[0].2) {
                            for &(key, slot, _) in STATIC_ICONS {
                                tex_map.insert(String::from(key), slot);
                            }
                        }
                        last_vp_img_keys.clear();
                        settings_cache_label = String::from("0 KB");
                        let ui = ui_text(app_lang);
                        settings_toast = format!(
                            "{}{}{}",
                            ui.toast_cache_cleared_prefix, n, ui.toast_cache_cleared_suffix
                        );
                    } else if (156..=192).contains(&ty) && (14..=306).contains(&tx) {
                        license_scroll_y = 0;
                        mode = AppMode::Licenses;
                    }
                }
            }
            AppMode::Licenses => {
                if stick_scroll_dy != 0 {
                    license_scroll_y = (license_scroll_y + stick_scroll_dy).clamp(0, license_max_scroll);
                }
                if down.contains(KeyPad::B) {
                    mode = AppMode::Settings;
                } else if let Some((tx, ty)) = tap_pos {
                    if ty >= 200 && (100..=220).contains(&tx) {
                        mode = AppMode::Settings;
                    } else if ty >= 8 && ty < 197 && (12..=308).contains(&tx) {
                        let idx = ((ty - 8) / 27) as usize;
                        if idx < OPEN_SOURCE_LICENSES.len() {
                            license_selected = idx;
                            license_scroll_y = 0;
                        }
                    }
                }
            }
            AppMode::RoomDetail(ridx) => {
                if let Some(room) = loc_view.rooms.get(ridx) {
                    let count = room.friend_indices.len();
                    detail_max_scroll = ((count as i32) * 48 - 160).max(0);
                    if stick_scroll_dy != 0 {
                        detail_scroll_y = (detail_scroll_y + stick_scroll_dy).clamp(0, detail_max_scroll);
                    }
                    if nav_up_down && detail_selected > 0 {
                        detail_selected -= 1;
                    }
                    if nav_down_down && detail_selected + 1 < count {
                        detail_selected += 1;
                    }
                    if down.contains(KeyPad::B) {
                        room_toast.clear();
                        mode = AppMode::MainTabs;
                    } else if down.contains(KeyPad::X) {
                        if let Some(ref c) = auth_cookie {
                            room_toast = ui_text(app_lang).room_toast_inviting.to_string();
                            send_p0(NetCmd::InviteMyself {
                                cookie: c.clone(),
                                location: room.location.clone(),
                            });
                        }
                    } else if down.contains(KeyPad::Y) {
                        if let Some(ref c) = auth_cookie {
                            room_toast = ui_text(app_lang).room_toast_refreshing.to_string();
                            send_p0(NetCmd::FetchInstance {
                                cookie: c.clone(),
                                location: room.location.clone(),
                                force: true,
                            });
                        }
                    } else if down.contains(KeyPad::A) {
                        if let Some(&fidx) = room.friend_indices.get(detail_selected) {
                            let idx = fidx as usize;
                            if idx < friends.len() {
                                friend_bio_expanded = false;
                                detail_scroll_y = 0;
                                mode = AppMode::FriendDetail {
                                    idx,
                                    is_offline: false,
                                    ret: ReturnTarget::RoomDetail(ridx),
                                };
                                if let Some(ref c) = auth_cookie {
                                    let uid = friends[idx].id.to_string();
                                    friend_profile_failed.remove(&uid);
                                    if !friend_profiles.contains_key(&uid) {
                                        send_p0(NetCmd::FetchFriendProfile {
                                            cookie: c.clone(),
                                            user_id: uid,
                                        });
                                    }
                                }
                            }
                        }
                    } else if let Some((tx, ty)) = tap_pos {
                        if ty >= 200 {
                            if tx <= 88 {
                                // ‹ 返回
                                room_toast.clear();
                                mode = AppMode::MainTabs;
                            } else if (90..=238).contains(&tx) {
                                // 邀请自己加入
                                if let Some(ref c) = auth_cookie {
                                    room_toast = ui_text(app_lang).room_toast_inviting.to_string();
                                    send_p0(NetCmd::InviteMyself {
                                        cookie: c.clone(),
                                        location: room.location.clone(),
                                    });
                                }
                            } else if tx >= 242 {
                                // 刷新
                                if let Some(ref c) = auth_cookie {
                                    room_toast = ui_text(app_lang).room_toast_refreshing.to_string();
                                    send_p0(NetCmd::FetchInstance {
                                        cookie: c.clone(),
                                        location: room.location.clone(),
                                        force: true,
                                    });
                                }
                            }
                        } else if ty >= 30 {
                            let idx_in_room = (((ty as i32) - 32 + detail_scroll_y) / 48) as usize;
                            if let Some(&fidx) = room.friend_indices.get(idx_in_room) {
                                let idx = fidx as usize;
                                if idx < friends.len() {
                                    detail_selected = idx_in_room;
                                    friend_bio_expanded = false;
                                    detail_scroll_y = 0;
                                    mode = AppMode::FriendDetail {
                                        idx,
                                        is_offline: false,
                                        ret: ReturnTarget::RoomDetail(ridx),
                                    };
                                    if let Some(ref c) = auth_cookie {
                                        let uid = friends[idx].id.to_string();
                                        friend_profile_failed.remove(&uid);
                                        if !friend_profiles.contains_key(&uid) {
                                            send_p0(NetCmd::FetchFriendProfile {
                                                cookie: c.clone(),
                                                user_id: uid,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    mode = AppMode::MainTabs;
                }
            }
            AppMode::GroupFriends { is_private } => {
                let indices = if is_private {
                    &loc_view.private_friends
                } else {
                    &loc_view.web_friends
                };
                let count = indices.len();
                detail_max_scroll = ((count as i32) * 48 - 160).max(0);
                if stick_scroll_dy != 0 {
                    detail_scroll_y = (detail_scroll_y + stick_scroll_dy).clamp(0, detail_max_scroll);
                }
                if nav_up_down && detail_selected > 0 {
                    detail_selected -= 1;
                }
                if nav_down_down && detail_selected + 1 < count {
                    detail_selected += 1;
                }
                if down.contains(KeyPad::B) {
                    mode = AppMode::MainTabs;
                } else if down.contains(KeyPad::A) {
                    if let Some(&fidx) = indices.get(detail_selected) {
                        let idx = fidx as usize;
                        if idx < friends.len() {
                            friend_bio_expanded = false;
                            detail_scroll_y = 0;
                            mode = AppMode::FriendDetail {
                                idx,
                                is_offline: false,
                                ret: ReturnTarget::GroupFriends { is_private },
                            };
                            if let Some(ref c) = auth_cookie {
                                let uid = friends[idx].id.to_string();
                                friend_profile_failed.remove(&uid);
                                if !friend_profiles.contains_key(&uid) {
                                    send_p0(NetCmd::FetchFriendProfile {
                                        cookie: c.clone(),
                                        user_id: uid,
                                    });
                                }
                            }
                        }
                    }
                } else if let Some((tx, ty)) = tap_pos {
                    if ty >= 200 && (90..=230).contains(&tx) {
                        mode = AppMode::MainTabs;
                    } else if ty >= 30 && ty < 200 {
                        let pos_idx = (((ty as i32) - 32 + detail_scroll_y) / 48) as usize;
                        if let Some(&fidx) = indices.get(pos_idx) {
                            let idx = fidx as usize;
                            if idx < friends.len() {
                                detail_selected = pos_idx;
                                friend_bio_expanded = false;
                                detail_scroll_y = 0;
                                mode = AppMode::FriendDetail {
                                    idx,
                                    is_offline: false,
                                    ret: ReturnTarget::GroupFriends { is_private },
                                };
                                if let Some(ref c) = auth_cookie {
                                    let uid = friends[idx].id.to_string();
                                    friend_profile_failed.remove(&uid);
                                    if !friend_profiles.contains_key(&uid) {
                                        send_p0(NetCmd::FetchFriendProfile {
                                            cookie: c.clone(),
                                            user_id: uid,
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
            AppMode::FriendDetail { idx: _, is_offline: _, ret } => {
                if stick_scroll_dy != 0 {
                    detail_scroll_y = (detail_scroll_y + stick_scroll_dy).clamp(0, detail_max_scroll);
                }
                let go_back = |r: ReturnTarget| match r {
                    ReturnTarget::MainTabs => AppMode::MainTabs,
                    ReturnTarget::RoomDetail(ri) => AppMode::RoomDetail(ri),
                    ReturnTarget::GroupFriends { is_private } => AppMode::GroupFriends { is_private },
                };
                if down.contains(KeyPad::B) {
                    link_qr = None;
                    detail_scroll_y = 0;
                    mode = go_back(ret);
                } else if let Some((tx, ty)) = tap_pos {
                    if ty >= 200 && (90..=230).contains(&tx) {
                        link_qr = None;
                        detail_scroll_y = 0;
                        mode = go_back(ret);
                    } else if let Some(by) = friend_bio_toggle_y {
                        if tx >= 216 && (ty as f32) >= by - 4.0 && (ty as f32) <= by + 26.0 {
                            friend_bio_expanded = !friend_bio_expanded;
                            if !friend_bio_expanded {
                                detail_scroll_y = 0;
                            }
                        }
                    }
                }
            }
            AppMode::MainTabs => {
                // 切 Tab 时清空本轮临时失败图片表，避免偶发网络抖动导致某张头像被永久跳过
                if down.contains(KeyPad::L) {
                    link_qr = None;
                    failed_imgs.clear();
                    active_tab = (active_tab + 3) % 4;
                }
                if down.contains(KeyPad::R) {
                    link_qr = None;
                    failed_imgs.clear();
                    active_tab = (active_tab + 1) % 4;
                }
                if down.contains(KeyPad::X) {
                    if let Some(ref c) = auth_cookie {
                        failed_imgs.clear();
                        status_msg = ui_text(app_lang).status_refreshing.to_string();
                        send_p0(NetCmd::RefreshAll(c.clone()));
                    }
                }
                if down.contains(KeyPad::B) && link_qr.is_some() {
                    link_qr = None;
                }

                // 应用 Circle Pad / D-Pad 滚动
                if stick_scroll_dy != 0 {
                    match active_tab {
                        0 => rooms_scroll.scroll_by(stick_scroll_dy),
                        1 => friends_scroll.scroll_by(stick_scroll_dy),
                        3 => my_scroll_y = (my_scroll_y + stick_scroll_dy).clamp(0, my_max_scroll),
                        _ => {}
                    }
                }
                if active_tab == 2 {
                    if nav_down_down && notif_selected + 1 < notifs.len() {
                        notif_selected += 1;
                    }
                    if nav_up_down && notif_selected > 0 {
                        notif_selected -= 1;
                    }
                }

                if let Some((tx, ty)) = tap_pos {
                    if (ty as i32) >= BOTTOM_LIST_VIEWPORT_H {
                        let tab_idx = ((tx.saturating_sub(8)) / 77).min(3) as usize;
                        link_qr = None;
                        failed_imgs.clear();
                        active_tab = tab_idx;
                    } else {
                        match active_tab {
                            0 => {
                                // 点击「在玩」列表中的世界卡片，或底部的「私人房间 / 网页端活跃」
                                let logical_y = (ty as i32) + rooms_scroll.scroll_y - 8;
                                if logical_y >= 0 {
                                    let rooms_total_h = (loc_view.rooms.len() as i32) * ROOM_ITEM_STRIDE;
                                    if logical_y < rooms_total_h {
                                        let ridx = (logical_y / ROOM_ITEM_STRIDE) as usize;
                                        if let Some(room) = loc_view.rooms.get(ridx) {
                                            detail_scroll_y = 0;
                                            detail_selected = 0;
                                            room_toast.clear();
                                            mode = AppMode::RoomDetail(ridx);
                                            if let Some(ref c) = auth_cookie {
                                                if !instances.contains_key(&room.location) {
                                                    let _ = cmd_tx.send(NetCmd::FetchInstance {
                                                        cookie: c.clone(),
                                                        location: room.location.clone(),
                                                        force: false,
                                                    });
                                                }
                                            }
                                        }
                                    } else {
                                        let after = logical_y - rooms_total_h;
                                        if after < 40 {
                                            detail_scroll_y = 0;
                                            detail_selected = 0;
                                            mode = AppMode::GroupFriends { is_private: true };
                                        } else if after < 84 {
                                            detail_scroll_y = 0;
                                            detail_selected = 0;
                                            mode = AppMode::GroupFriends { is_private: false };
                                        }
                                    }
                                }
                            }
                            1 => {
                                // 下屏顶部 y<28 为 5 分类胶囊筛选栏（在线 / 离线 / 3 个收藏分组）
                                if ty < 28 {
                                    let new_cat = ((tx.saturating_sub(4)) / 63).min(4) as usize;
                                    if new_cat != friend_cat {
                                        friend_cat = new_cat;
                                        failed_imgs.clear();
                                        let cnt = if friend_cat == 0 {
                                            friends.len()
                                        } else if friend_cat == 1 {
                                            if !offline_loaded {
                                                if let Some(ref c) = auth_cookie {
                                                    send_p0(NetCmd::FetchOfflineFriends(c.clone()));
                                                }
                                            }
                                            offline_friends.len()
                                        } else {
                                            let gi = friend_cat - 2;
                                            let ids = &favorites.group_user_ids[gi];
                                            if !offline_loaded {
                                                if let Some(ref c) = auth_cookie {
                                                    send_p0(NetCmd::FetchOfflineFriends(c.clone()));
                                                }
                                            }
                                            friends.iter().filter(|f| ids.contains(&f.id)).count()
                                                + offline_friends.iter().filter(|f| ids.contains(&f.id)).count()
                                        };
                                        friends_scroll = DualScreenScroll::new((cnt as i32) * FRIEND_ITEM_STRIDE + 48);
                                    }
                                } else {
                                    let logical_y = (ty as i32) + friends_scroll.scroll_y - 32;
                                    if logical_y >= 0 {
                                        let row_idx = (logical_y / FRIEND_ITEM_STRIDE) as usize;
                                        let picked: Option<(usize, bool)> = if friend_cat == 0 {
                                            (row_idx < friends.len()).then_some((row_idx, false))
                                        } else if friend_cat == 1 {
                                            (row_idx < offline_friends.len()).then_some((row_idx, true))
                                        } else {
                                            let ids = &favorites.group_user_ids[friend_cat - 2];
                                            let mut mapped: Vec<(usize, bool)> = friends
                                                .iter()
                                                .enumerate()
                                                .filter(|(_, f)| ids.contains(&f.id))
                                                .map(|(i, _)| (i, false))
                                                .collect();
                                            mapped.extend(
                                                offline_friends
                                                    .iter()
                                                    .enumerate()
                                                    .filter(|(_, f)| ids.contains(&f.id))
                                                    .map(|(i, _)| (i, true)),
                                            );
                                            mapped.get(row_idx).copied()
                                        };
                                        if let Some((idx, is_off)) = picked {
                                            friend_bio_expanded = false;
                                            detail_scroll_y = 0;
                                            mode = AppMode::FriendDetail {
                                                idx,
                                                is_offline: is_off,
                                                ret: ReturnTarget::MainTabs,
                                            };
                                            if let Some(ref c) = auth_cookie {
                                                let uid = if is_off {
                                                    offline_friends[idx].id.to_string()
                                                } else {
                                                    friends[idx].id.to_string()
                                                };
                                                friend_profile_failed.remove(&uid);
                                                if !friend_profiles.contains_key(&uid) {
                                                    send_p0(NetCmd::FetchFriendProfile {
                                                        cookie: c.clone(),
                                                        user_id: uid,
                                                    });
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            2 => {
                                if ty < 8 {
                                    // 忽略顶部边距误触
                                } else {
                                    let idx = ((ty as i32 - 8) / NOTIF_ITEM_STRIDE) as usize;
                                    if idx < notifs.len() {
                                        notif_selected = idx;
                                        if let Some(ref c) = auth_cookie {
                                            let n = &notifs[idx];
                                            let (can_ok, _can_no, can_del) = n.kind.supported_actions();
                                            if (230..=252).contains(&tx) && can_ok && n.version == 1 {
                                                send_p0(NetCmd::AcceptNotification {
                                                    cookie: c.clone(),
                                                    id: n.id.to_string(),
                                                });
                                            } else if ((256..=278).contains(&tx) || (282..=304).contains(&tx)) && can_del {
                                                send_p0(NetCmd::DeleteNotification {
                                                    cookie: c.clone(),
                                                    id: n.id.to_string(),
                                                    version: n.version,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                            3 => {
                                let foot_y = my_links_y + 50.0;
                                if tx >= 272 && ty >= 164 && ty <= 202 {
                                    if let Some(ref b) = my_brief {
                                        edit_status_val = if b.status == UserStatus::Offline {
                                            UserStatus::Active
                                        } else {
                                            b.status
                                        };
                                        edit_status_desc = b.status_description.to_string();
                                        mode = AppMode::EditStatus;
                                    }
                                } else if my_bio_toggle_y
                                    .map(|by| tx >= 216 && (ty as f32) >= by - 4.0 && (ty as f32) <= by + 26.0)
                                    .unwrap_or(false)
                                {
                                    my_bio_expanded = !my_bio_expanded;
                                    if !my_bio_expanded {
                                        my_scroll_y = 0;
                                    }
                                } else if (ty as f32) >= my_links_y && (ty as f32) <= my_links_y + 36.0 {
                                    if let Some(ref p) = my_profile {
                                        let link_idx = (tx.saturating_sub(18) / 32) as usize;
                                        if let Some(url) = p.bio_links.get(link_idx) {
                                            link_qr = QrCode::new(url.as_bytes()).ok().map(|q| (q, url.clone()));
                                        }
                                    }
                                } else if (ty as f32) >= foot_y && (ty as f32) <= foot_y + 38.0 && tx < 155 {
                                    // 0ms 秒开 07 · 设置页面，缓存大小交由后台线程异步统计
                                    settings_toast.clear();
                                    settings_cache_label = ui_text(app_lang).cache_calculating.to_string();
                                    send_p0(NetCmd::CalcCacheSize);
                                    mode = AppMode::Settings;
                                } else if (ty as f32) >= foot_y && (ty as f32) <= foot_y + 38.0 && tx >= 165 {
                                    // 退出登录：保留本地多账号列表，同时彻底清空内存状态与后台缓存防止跨账号污染
                                    auth_cookie = None;
                                    friends.clear();
                                    offline_friends.clear();
                                    offline_loaded = false;
                                    favorites = FriendFavoritesData::default();
                                    friend_cat = 0;
                                    loc_view = FriendLocationView::default();
                                    instances.clear();
                                    notifs.clear();
                                    my_brief = None;
                                    my_profile = None;
                                    friend_profiles.clear();
                                    friend_profile_failed.clear();
                                    link_qr = None;
                                    tex_map.clear();
                                    failed_imgs.clear();
                                    for o in &mut slot_owner {
                                        *o = None;
                                    }
                                    for &(key, slot, _) in STATIC_ICONS {
                                        tex_map.insert(String::from(key), slot);
                                    }
                                    last_vp_inst_keys.clear();
                                    last_vp_img_keys.clear();
                                    my_scroll_y = 0;
                                    my_bio_expanded = false;
                                    send_p0(NetCmd::ResetSession);
                                    saved_accounts = load_saved_accounts(app_lang);
                                    account_selected = 0;
                                    mode = if saved_accounts.is_empty() {
                                        AppMode::QrLogin
                                    } else {
                                        AppMode::AccountSelect
                                    };
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        // 3.5) 确定性按视口正序调度器：
        // - 在 00 账号选择页（即使尚未登录 / 刚退出登录），自动加载所有已保存账号的头像（优先 SD 卡秒出）
        // - 其余页面严格从上到下收集当前屏幕可见的缺失项（跳过已失败项，绝不死循环堵死队列）
        if mode == AppMode::AccountSelect {
            let mut acc_imgs: Vec<NetImageReq> = Vec::new();
            for acc in saved_accounts.iter().take(4) {
                let key = format!("acc:{}", acc.display_name);
                if !acc.avatar_url.is_empty()
                    && !tex_map.contains_key(&key)
                    && !failed_imgs.contains(&key)
                {
                    acc_imgs.push(NetImageReq {
                        key,
                        url: acc.avatar_url.clone(),
                        cookie: acc.auth_cookie.clone(),
                        circle_mask: true,
                    });
                }
            }
            let img_keys: Vec<String> = acc_imgs.iter().map(|r| r.key.clone()).collect();
            if img_keys != last_vp_img_keys {
                last_vp_img_keys = img_keys;
                let _ = cmd_tx.send(NetCmd::SetViewportImages(acc_imgs));
            }
        } else if let Some(ref c) = auth_cookie {
            let mut vp_insts: Vec<String> = Vec::new();
            let mut vp_imgs: Vec<NetImageReq> = Vec::new();
            let mut push_img = |key: String, url: String, circle_mask: bool| {
                if !url.is_empty()
                    && !tex_map.contains_key(&key)
                    && !failed_imgs.contains(&key)
                    && !vp_imgs.iter().any(|r| r.key == key)
                {
                    vp_imgs.push(NetImageReq {
                        key,
                        url,
                        cookie: c.clone(),
                        circle_mask,
                    });
                }
            };

            match mode {
                AppMode::MainTabs if active_tab == 0 => {
                    // 第 1 遍：从上到下收集可见房间（上屏 + 下屏），优先派发世界信息(P1)与世界封面(P2前段)
                    let mut visible_rooms: Vec<&vrcds_store::rooms::RoomGroup> = Vec::new();
                    let mut cursor_y = 8;
                    for room in &loc_view.rooms {
                        let visible = rooms_scroll.project_to_top_screen(cursor_y, 54, 8).is_some()
                            || rooms_scroll.project_to_bottom_screen(cursor_y, 54, 8).is_some();
                        if visible {
                            visible_rooms.push(room);
                            if !instances.contains_key(&room.location) {
                                vp_insts.push(room.location.clone());
                            } else if let Some(inst) = instances.get(&room.location) {
                                if let Some(thumb) = to_cdn_thumbnail_url(&inst.world_thumb_raw_url, 64) {
                                    push_img(format!("wrld:{}", inst.world_id), thumb, false);
                                }
                            }
                        }
                        cursor_y += ROOM_ITEM_STRIDE;
                    }
                    // 第 2 遍：等当前屏世界封面全部排完，再按从上到下排房内好友小头像
                    for room in visible_rooms {
                        for &fidx in room.friend_indices.iter().take(4) {
                            if let Some(f) = friends.get(fidx as usize) {
                                if let Some(thumb) = to_cdn_thumbnail_url(&f.avatar_raw_url, 64) {
                                    push_img(format!("usr:{}", f.id), thumb, true);
                                }
                            }
                        }
                    }
                }
                AppMode::MainTabs if active_tab == 1 => {
                    let mut cursor_y = 32;
                    let list_refs: Vec<&FriendSummary> = if friend_cat == 0 {
                        friends.iter().collect()
                    } else if friend_cat == 1 {
                        offline_friends.iter().collect()
                    } else {
                        let ids = &favorites.group_user_ids[friend_cat - 2];
                        let mut v: Vec<&FriendSummary> = friends.iter().filter(|f| ids.contains(&f.id)).collect();
                        v.extend(offline_friends.iter().filter(|f| ids.contains(&f.id)));
                        v
                    };
                    for f in list_refs {
                        let visible = friends_scroll.project_to_top_screen(cursor_y, 44, 8).is_some()
                            || friends_scroll.project_to_bottom_screen(cursor_y, 44, 8).is_some();
                        if visible {
                            if let Some(thumb) = to_cdn_thumbnail_url(&f.avatar_raw_url, 64) {
                                push_img(format!("usr:{}", f.id), thumb, true);
                            }
                        }
                        cursor_y += FRIEND_ITEM_STRIDE;
                    }
                }
                AppMode::MainTabs if active_tab == 3 => {
                    if let Some(ref p) = my_profile {
                        if let Some(av) = to_cdn_thumbnail_url(&p.avatar_raw_url, 64) {
                            push_img("me:avatar".into(), av, true);
                        }
                        for (i, b) in p.showcased_badges.iter().take(4).enumerate() {
                            push_img(format!("bdg:{i}"), b.image_url.clone(), false);
                        }
                    }
                    if let Some(ref b) = my_brief {
                        if let Some(inst) = instances.get(&b.location) {
                            if let Some(thumb) = to_cdn_thumbnail_url(&inst.world_thumb_raw_url, 64) {
                                push_img(format!("wrld:{}", inst.world_id), thumb, false);
                            }
                        }
                    }
                }
                AppMode::RoomDetail(ridx) => {
                    if let Some(room) = loc_view.rooms.get(ridx) {
                        if !instances.contains_key(&room.location) {
                            vp_insts.push(room.location.clone());
                        } else if let Some(inst) = instances.get(&room.location) {
                            if let Some(thumb) = to_cdn_thumbnail_url(&inst.world_thumb_raw_url, 64) {
                                push_img(format!("wrld:{}", inst.world_id), thumb, false);
                            }
                        }
                        for (i, &fidx) in room.friend_indices.iter().enumerate() {
                            let y = 32 + (i as i32) * 48 - detail_scroll_y;
                            if y + 42 >= 24 && y <= 202 {
                                if let Some(f) = friends.get(fidx as usize) {
                                    if let Some(thumb) = to_cdn_thumbnail_url(&f.avatar_raw_url, 64) {
                                        push_img(format!("usr:{}", f.id), thumb, true);
                                    }
                                }
                            }
                        }
                    }
                }
                AppMode::GroupFriends { is_private } => {
                    let indices = if is_private {
                        &loc_view.private_friends
                    } else {
                        &loc_view.web_friends
                    };
                    for (i, &fidx) in indices.iter().enumerate() {
                        let y = 32 + (i as i32) * 48 - detail_scroll_y;
                        if y + 42 >= 24 && y <= 202 {
                            if let Some(f) = friends.get(fidx as usize) {
                                if let Some(thumb) = to_cdn_thumbnail_url(&f.avatar_raw_url, 64) {
                                    push_img(format!("usr:{}", f.id), thumb, true);
                                }
                            }
                        }
                    }
                }
                AppMode::FriendDetail { idx, is_offline, .. } => {
                    let friend_opt = if is_offline {
                        offline_friends.get(idx)
                    } else {
                        friends.get(idx)
                    };
                    if let Some(f) = friend_opt {
                        if let Some(thumb) = to_cdn_thumbnail_url(&f.avatar_raw_url, 64) {
                            push_img(format!("usr:{}", f.id), thumb, true);
                        }
                        if f.is_in_game && f.location.starts_with("wrld_") {
                            if !instances.contains_key(&f.location) {
                                vp_insts.push(f.location.clone());
                            } else if let Some(inst) = instances.get(&f.location) {
                                if let Some(thumb) = to_cdn_thumbnail_url(&inst.world_thumb_raw_url, 64) {
                                    push_img(format!("wrld:{}", inst.world_id), thumb, false);
                                }
                            }
                        }
                        if let Some(prof) = friend_profiles.get(f.id.as_str()) {
                            for (i, b) in prof.showcased_badges.iter().take(4).enumerate() {
                                push_img(format!("fbdg:{}:{i}", prof.id), b.image_url.clone(), false);
                            }
                        }
                    }
                }
                _ => {}
            }

            if vp_insts != last_vp_inst_keys {
                last_vp_inst_keys = vp_insts.clone();
                let _ = cmd_tx.send(NetCmd::SetViewportInstances {
                    cookie: c.clone(),
                    locations: vp_insts,
                });
            }
            let img_keys: Vec<String> = vp_imgs.iter().map(|r| r.key.clone()).collect();
            if img_keys != last_vp_img_keys {
                last_vp_img_keys = img_keys;
                let _ = cmd_tx.send(NetCmd::SetViewportImages(vp_imgs));
            }
        }

        // 4) 60 FPS 双屏渲染
        let my_st = my_brief.as_ref().map(|b| b.status).unwrap_or(UserStatus::AskMe);
        let my_in_game = my_brief.as_ref().map(|b| b.is_in_game).unwrap_or(false);

        c2d.frame_begin();
        match mode {
            AppMode::AccountSelect => {
                render_account_select(&c2d, &saved_accounts, account_selected, &tex_map, app_lang);
            }
            AppMode::QrLogin => {
                c2d.begin_top(theme::BG_BASE);
                c2d.set_layer(0.4);
                draw_qr_center(&c2d, qr_code.as_ref(), &status_msg, app_lang);

                c2d.begin_bottom(theme::BG_BASE);
                c2d.set_layer(0.4);
                let ui = ui_text(app_lang);
                let btns = [
                    (58.0f32, ui.qr_regenerate_btn),
                    (118.0f32, ui.password_login_btn),
                ];
                for (idx, (by, label)) in btns.iter().enumerate() {
                    let active = idx == login_selected_btn;
                    c2d.rect(24.0, *by, 272.0, 46.0, if active { theme::BG_SELECTED } else { theme::BG_SURFACE });
                    c2d.rect_outline(
                        24.0,
                        *by,
                        272.0,
                        46.0,
                        if active { 2.0 } else { 1.0 },
                        if active { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
                    );
                    c2d.text(160.0, *by + 14.0, 0.52, if active { theme::ACCENT_CYAN } else { theme::TEXT_PRIMARY }, true, label);
                }
                if !saved_accounts.is_empty() {
                    c2d.rect(114.0, 190.0, 92.0, 28.0, theme::BG_ELEVATED);
                    c2d.rect_outline(114.0, 190.0, 92.0, 28.0, 1.0, theme::BORDER_SUBTLE);
                    c2d.text(160.0, 196.0, 0.42, theme::TEXT_PRIMARY, true, ui.btn_back);
                }
            }
            AppMode::PasswordLogin => {
                render_password_login(
                    &c2d,
                    &pwd_username,
                    pwd_password.len(),
                    pwd_selected_btn,
                    &status_msg,
                    app_lang,
                );
            }
            AppMode::EditStatus => {
                render_edit_status(
                    &c2d,
                    my_brief.as_ref(),
                    edit_status_val,
                    &edit_status_desc,
                    &tex_map,
                    app_lang,
                );
            }
            AppMode::Settings => {
                render_settings(&c2d, app_lang, &settings_cache_label, &settings_toast, &tex_map);
            }
            AppMode::Licenses => {
                license_max_scroll = render_licenses(&c2d, license_selected, license_scroll_y, app_lang);
            }
            AppMode::RoomDetail(ridx) => {
                if let Some(room) = loc_view.rooms.get(ridx) {
                    let inst = instances.get(&room.location);
                    render_room_detail(
                        &c2d,
                        room,
                        inst,
                        &friends,
                        &tex_map,
                        detail_scroll_y,
                        detail_selected,
                        my_st,
                        my_in_game,
                        &room_toast,
                        app_lang,
                    );
                }
            }
            AppMode::GroupFriends { is_private } => {
                let ui = ui_text(app_lang);
                let (title, sub, indices) = if is_private {
                    (ui.private_room, ui.private_room_subtitle, &loc_view.private_friends)
                } else {
                    (ui.web_active, ui.web_active_subtitle, &loc_view.web_friends)
                };
                render_group_friends(
                    &c2d,
                    title,
                    sub,
                    indices,
                    &friends,
                    &tex_map,
                    detail_scroll_y,
                    detail_selected,
                    my_st,
                    my_in_game,
                    app_lang,
                );
            }
            AppMode::FriendDetail { idx: fidx, is_offline, .. } => {
                let friend_opt = if is_offline {
                    offline_friends.get(fidx)
                } else {
                    friends.get(fidx)
                };
                if let Some(f) = friend_opt {
                    let prof = friend_profiles.get(f.id.as_str());
                    let pronouns = prof.map(|p| p.pronouns.as_str()).unwrap_or("");
                    let langs: &[&'static str] = prof.map(|p| p.languages.as_slice()).unwrap_or(&[]);
                    let badge_keys: Vec<String> = prof
                        .map(|p| {
                            p.showcased_badges
                                .iter()
                                .enumerate()
                                .map(|(i, _)| format!("fbdg:{}:{i}", p.id))
                                .collect()
                        })
                        .unwrap_or_default();
                    let w_inst = instances.get(&f.location);
                    let ui = ui_text(app_lang);

                    draw_unified_profile_top(
                        &c2d,
                        ui.friend_profile_title,
                        my_st,
                        my_in_game,
                        &format!("usr:{}", f.id),
                        &f.display_name,
                        pronouns,
                        f.status,
                        &f.status_description,
                        f.is_in_game,
                        Some(f.platform),
                        langs,
                        &badge_keys,
                        w_inst,
                        &tex_map,
                        app_lang,
                    );

                    let (t_y, max_s) = render_friend_detail_bottom(
                        &c2d,
                        prof,
                        friend_profile_failed.contains(f.id.as_str()),
                        friend_bio_expanded,
                        detail_scroll_y,
                        app_lang,
                    );
                    friend_bio_toggle_y = t_y;
                    detail_max_scroll = max_s;
                }
            }
            AppMode::MainTabs => match active_tab {
                0 => render_rooms_tab(&c2d, &friends, &loc_view, &instances, &tex_map, &rooms_scroll, my_st, my_in_game, app_lang),
                1 => {
                    let fav_names = [
                        favorites.group_names[0].as_str(),
                        favorites.group_names[1].as_str(),
                        favorites.group_names[2].as_str(),
                    ];
                    if friend_cat == 0 {
                        render_friends_tab(
                            &c2d, &friends, &instances, &tex_map, &friends_scroll,
                            my_st, my_in_game, &status_msg, 0, &fav_names, app_lang,
                        );
                    } else if friend_cat == 1 {
                        render_friends_tab(
                            &c2d, &offline_friends, &instances, &tex_map, &friends_scroll,
                            my_st, my_in_game, &status_msg, 1, &fav_names, app_lang,
                        );
                    } else {
                        let ids = &favorites.group_user_ids[friend_cat - 2];
                        let mut filtered: Vec<FriendSummary> = friends
                            .iter()
                            .filter(|f| ids.contains(&f.id))
                            .cloned()
                            .collect();
                        filtered.extend(
                            offline_friends
                                .iter()
                                .filter(|f| ids.contains(&f.id))
                                .cloned(),
                        );
                        render_friends_tab(
                            &c2d, &filtered, &instances, &tex_map, &friends_scroll,
                            my_st, my_in_game, &status_msg, friend_cat, &fav_names, app_lang,
                        );
                    }
                }
                2 => render_notifications_tab(&c2d, &notifs, notif_selected, my_st, my_in_game, app_lang),
                _ => {
                    let (t_y, l_y, max_s) = render_my_tab(
                        &c2d,
                        my_brief.as_ref(),
                        my_profile.as_ref(),
                        &instances,
                        &tex_map,
                        link_qr.as_ref().map(|(q, u)| (q, u.as_str())),
                        my_scroll_y,
                        my_bio_expanded,
                        app_lang,
                    );
                    my_bio_toggle_y = t_y;
                    my_links_y = l_y;
                    my_max_scroll = max_s;
                }
            },
        }
        c2d.frame_end();
    }

    // 优雅秒退：立刻 shutdown 中断阻塞中的 socket（≤50ms），最多等待后台线程 500ms 干净收尾，
    // 彻底根治 Old 3DS 按 START 退出卡死与按 HOME 关掉软件等半天的问题
    vrcds_net_3ds::request_network_abort();
    drop(cmd_tx);
    let mut joined = false;
    for _ in 0..50 {
        if worker_done.load(std::sync::atomic::Ordering::Acquire) {
            let _ = net_handle.join();
            joined = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if joined {
        vrcds_net_3ds::close_network_pool();
    }
    drop(c2d);
    if joined {
        drop(_soc);
    } else {
        // 极端情况下后台线程仍卡在不可中断的 DNS 解析中，跳过 socExit() 防死锁，交由 3DS OS 秒级回收进程
        std::mem::forget(_soc);
    }
}

#[cfg(not(target_os = "horizon"))]
fn main() {
    println!("vrcds-app 是 Nintendo 3DS 专用程序，请在 WSL 中运行 `cargo 3ds build -p vrcds-app`。");
}
