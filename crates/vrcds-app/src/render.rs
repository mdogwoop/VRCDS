//! VRCDS 全套 Nintendo 3DS 双屏 `citro2d` 硬件加速渲染器
//!
//! 已接入 PICA200 真实硬件纹理池：
//! - 圆形玩家头像（64×64 RGBA4444 + 圆形 Alpha 裁切，8 KB/张）
//! - 世界封面（64×64 RGBA4444，8 KB/张）
//! - 个人展示徽章（透明 PNG 64×64 RGBA4444）

#![cfg(target_os = "horizon")]

use std::borrow::Cow;
use std::collections::HashMap;

use qrcode::{Color, QrCode};
use vrcds_protocol::location::RegionFlag;
use vrcds_protocol::models::{
    CurrentUserBrief, FriendSummary, InstanceSummary, NotificationItem, Platform, ProfileOverview,
    UserStatus,
};
use vrcds_store::rooms::FriendLocationView;
use vrcds_store::scroll::{DualScreenScroll, BOTTOM_LIST_VIEWPORT_H, SCREEN_HEIGHT};
use vrcds_ui_c2d::{rgba, theme, C2dRenderer};

use crate::licenses::OPEN_SOURCE_LICENSES;
use crate::i18n::{ui_text, UiText};
use crate::net::{AppLang, SavedAccount};

pub const FRIEND_ITEM_H: i32 = 38;
pub const FRIEND_ITEM_STRIDE: i32 = 43;
pub const ROOM_ITEM_H: i32 = 54;
pub const ROOM_ITEM_STRIDE: i32 = 60;
pub const NOTIF_ITEM_H: i32 = 46;
pub const NOTIF_ITEM_STRIDE: i32 = 52;

pub fn status_color(st: UserStatus) -> u32 {
    match st {
        UserStatus::JoinMe => rgba(0x42, 0xCA, 0xFF, 0xFF),
        UserStatus::Active => rgba(0x51, 0xE5, 0x7E, 0xFF),
        UserStatus::AskMe => rgba(0xF5, 0x9E, 0x0B, 0xFF),
        UserStatus::Busy => rgba(0xEF, 0x44, 0x44, 0xFF),
        UserStatus::Offline => rgba(0x64, 0x74, 0x8B, 0xFF),
    }
}

pub fn draw_status_dot(c2d: &C2dRenderer, cx: f32, cy: f32, r: f32, st: UserStatus, in_game: bool) {
    let col = status_color(st);
    c2d.circle_over(cx, cy, r, col);
    if !in_game {
        c2d.circle_over(cx, cy, (r - 1.8).max(1.2), theme::BG_BASE);
    }
}

/// 绘制圆形玩家头像（命中显存纹理则直接画真实圆形头像，否则画深灰占位圆）
fn draw_avatar_circle(
    c2d: &C2dRenderer,
    tex_map: &HashMap<String, u32>,
    tex_key: &str,
    cx: f32,
    cy: f32,
    radius: f32,
) {
    if let Some(&slot) = tex_map.get(tex_key) {
        let d = radius * 2.0;
        c2d.draw_tex(slot, cx - radius, cy - radius, d, d);
    } else {
        c2d.circle(cx, cy, radius, theme::BG_ELEVATED);
    }
}

pub fn draw_flag(c2d: &C2dRenderer, x: f32, y: f32, region: RegionFlag) {
    match region {
        RegionFlag::Jp => {
            c2d.rect(x, y, 15.0, 10.0, rgba(0xF8, 0xFA, 0xFC, 0xFF));
            c2d.circle(x + 7.5, y + 5.0, 2.8, rgba(0xE1, 0x1D, 0x48, 0xFF));
        }
        RegionFlag::Us => {
            c2d.rect(x, y, 15.0, 10.0, rgba(0xFF, 0xFF, 0xFF, 0xFF));
            for i in 0..4 {
                c2d.rect(x, y + (i as f32) * 2.8, 15.0, 1.4, rgba(0xDC, 0x26, 0x26, 0xFF));
            }
            c2d.rect(x, y, 6.5, 5.5, rgba(0x1D, 0x4E, 0xD8, 0xFF));
        }
        RegionFlag::Eu => {
            c2d.rect(x, y, 15.0, 10.0, rgba(0x1D, 0x4E, 0xD8, 0xFF));
            c2d.circle(x + 7.5, y + 5.0, 2.6, rgba(0xFA, 0xCC, 0x15, 0xFF));
            c2d.circle(x + 7.5, y + 5.0, 1.5, rgba(0x1D, 0x4E, 0xD8, 0xFF));
        }
        RegionFlag::Gb => {
            c2d.rect(x, y, 15.0, 10.0, rgba(0x1E, 0x3A, 0x8A, 0xFF));
            c2d.rect(x, y + 3.5, 15.0, 3.0, rgba(0xFF, 0xFF, 0xFF, 0xFF));
            c2d.rect(x + 6.0, y, 3.0, 10.0, rgba(0xFF, 0xFF, 0xFF, 0xFF));
            c2d.rect(x, y + 4.2, 15.0, 1.6, rgba(0xDC, 0x26, 0x26, 0xFF));
            c2d.rect(x + 6.7, y, 1.6, 10.0, rgba(0xDC, 0x26, 0x26, 0xFF));
        }
        RegionFlag::Unknown => {
            c2d.rect(x, y, 15.0, 10.0, theme::BG_ELEVATED);
        }
    }
}

pub fn draw_platform_icon(c2d: &C2dRenderer, x: f32, y: f32, plat: Platform) {
    match plat {
        Platform::Windows => {
            let col = theme::ACCENT_CYAN;
            c2d.rect(x, y, 4.5, 4.5, col);
            c2d.rect(x + 5.5, y, 4.5, 4.5, col);
            c2d.rect(x, y + 5.5, 4.5, 4.5, col);
            c2d.rect(x + 5.5, y + 5.5, 4.5, 4.5, col);
        }
        Platform::Android => {
            let col = rgba(0x51, 0xE5, 0x7E, 0xFF);
            c2d.circle(x + 5.0, y + 6.0, 4.5, col);
            c2d.rect(x + 0.5, y + 6.0, 9.0, 4.0, col);
        }
        Platform::Ios => {
            let col = rgba(0xE2, 0xE8, 0xF0, 0xFF);
            c2d.circle(x + 5.0, y + 6.5, 4.0, col);
            c2d.rect(x + 4.5, y + 1.0, 2.0, 2.0, col);
        }
        _ => {}
    }
}

pub fn draw_top_bar(c2d: &C2dRenderer, title: &str, my_status: UserStatus, my_in_game: bool) {
    c2d.set_layer(0.85);
    c2d.rect(0.0, 0.0, 400.0, 22.0, theme::BG_SURFACE);
    c2d.rect(0.0, 21.0, 400.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(10.0, 4.0, 0.44, theme::ACCENT_CYAN, false, "VRCDS");
    draw_status_dot(c2d, 58.0, 11.0, 3.5, my_status, my_in_game);
    c2d.text(68.0, 4.0, 0.42, theme::TEXT_SECONDARY, false, title);
}

pub fn draw_bottom_nav_lang(c2d: &C2dRenderer, active_tab: usize, lang: AppLang) {
    let ui = ui_text(lang);
    c2d.set_layer(0.85);
    let nav_y = BOTTOM_LIST_VIEWPORT_H as f32;
    c2d.rect(0.0, nav_y, 320.0, (SCREEN_HEIGHT - BOTTOM_LIST_VIEWPORT_H) as f32, theme::BG_SURFACE);
    c2d.rect(0.0, nav_y, 320.0, 1.0, theme::BORDER_SUBTLE);
    let tabs = [
        ui.nav_playing,
        ui.nav_friends,
        ui.nav_notifications,
        ui.nav_me,
    ];
    for (idx, lbl) in tabs.iter().enumerate() {
        let tx = 8.0 + (idx as f32) * 77.0;
        let active = idx == active_tab;
        c2d.rect(tx, nav_y + 5.0, 72.0, 22.0, if active { theme::BG_SELECTED } else { theme::BG_BASE });
        if active {
            c2d.rect_outline(tx, nav_y + 5.0, 72.0, 22.0, 1.0, theme::BORDER_FOCUS);
        }
        c2d.text(
            tx + 36.0,
            nav_y + 9.0,
            0.42,
            if active { theme::ACCENT_CYAN } else { theme::TEXT_SECONDARY },
            true,
            lbl,
        );
    }
}

pub fn draw_qr_center(c2d: &C2dRenderer, qr: Option<&QrCode>, caption: &str, lang: AppLang) {
    let ui = ui_text(lang);
    let qr_box: f32 = 152.0;
    let qr_x: f32 = (400.0 - qr_box) / 2.0;
    let qr_y: f32 = 24.0;
    c2d.rect(qr_x, qr_y, qr_box, qr_box, theme::QR_LIGHT);

    if let Some(q) = qr {
        let modules = q.width();
        let pad: f32 = 10.0;
        let cell: f32 = ((qr_box - pad * 2.0) / (modules as f32)).floor().max(2.0);
        let w = cell * (modules as f32);
        let sx = qr_x + (qr_box - w) / 2.0;
        let sy = qr_y + (qr_box - w) / 2.0;
        for y in 0..modules {
            for x in 0..modules {
                if q[(x, y)] == Color::Dark {
                    c2d.rect(sx + (x as f32) * cell, sy + (y as f32) * cell, cell, cell, theme::QR_DARK);
                }
            }
        }
    } else {
        c2d.text(200.0, 92.0, 0.45, theme::QR_DARK, true, ui.loading);
    }

    c2d.text(200.0, 192.0, 0.43, theme::TEXT_SECONDARY, true, caption);
}

/// 渲染 00 · 账号选择页（已有本地账号时默认进入）
pub fn render_account_select(
    c2d: &C2dRenderer,
    accounts: &[SavedAccount],
    selected_idx: usize,
    tex_map: &HashMap<String, u32>,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);
    c2d.text(200.0, 34.0, 0.46, theme::ACCENT_CYAN, true, "VRCDS");
    let sel_name = accounts
        .get(selected_idx)
        .map(|a| a.display_name.as_str())
        .unwrap_or(ui.vrchat_account_fallback);
    let av_key = format!("acc:{sel_name}");
    draw_avatar_circle(c2d, tex_map, &av_key, 200.0, 108.0, 34.0);
    c2d.text(200.0, 154.0, 0.56, theme::TEXT_PRIMARY, true, sel_name);
    c2d.text(200.0, 182.0, 0.40, theme::TEXT_SECONDARY, true, ui.account_select_subtitle);

    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    c2d.rect(0.0, 0.0, 320.0, 28.0, theme::BG_SURFACE);
    c2d.text(
        12.0,
        6.0,
        0.44,
        theme::TEXT_PRIMARY,
        false,
        &format!("{} ({})", ui.saved_accounts_title, accounts.len()),
    );

    for (idx, acc) in accounts.iter().take(3).enumerate() {
        let y = 38.0 + (idx as f32) * 48.0;
        let sel = idx == selected_idx;
        c2d.rect(12.0, y, 296.0, 42.0, if sel { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(
            12.0,
            y,
            296.0,
            42.0,
            if sel { 1.5 } else { 1.0 },
            if sel { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
        );
        let ak = format!("acc:{}", acc.display_name);
        draw_avatar_circle(c2d, tex_map, &ak, 34.0, y + 21.0, 14.0);
        c2d.text(56.0, y + 7.0, 0.46, theme::TEXT_PRIMARY, false, &truncate_chars(&acc.display_name, 16));
        c2d.text(
            56.0,
            y + 24.0,
            0.34,
            theme::TEXT_SECONDARY,
            false,
            &format!("{} {}", ui.account_item_prefix, idx + 1),
        );
    }

    // 底部胶囊「+ 添加新账号」按钮 (y=196..226)
    let add_sel = selected_idx == accounts.len();
    c2d.rect(86.0, 196.0, 148.0, 28.0, if add_sel { theme::BG_SELECTED } else { theme::BG_ELEVATED });
    c2d.rect_outline(
        86.0,
        196.0,
        148.0,
        28.0,
        if add_sel { 1.5 } else { 1.0 },
        if add_sel { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
    );
    c2d.text(160.0, 202.0, 0.42, if add_sel { theme::ACCENT_CYAN } else { theme::TEXT_PRIMARY }, true, ui.add_account_btn);
}

fn draw_slim_world_card(
    c2d: &C2dRenderer,
    inst: &InstanceSummary,
    tex_map: &HashMap<String, u32>,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    let x = 14.0;
    let y = 104.0;
    c2d.rect(x, y, 372.0, 44.0, theme::BG_SURFACE);
    c2d.rect_outline(x, y, 372.0, 44.0, 1.0, theme::BORDER_SUBTLE);

    // 严格 4:3 比例世界封面 (48x36)，零拉伸变形
    c2d.rect(x + 6.0, y + 4.0, 48.0, 36.0, theme::BG_ELEVATED);
    let wkey = format!("wrld:{}", inst.world_id);
    if let Some(&slot) = tex_map.get(&wkey) {
        c2d.draw_tex(slot, x + 6.0, y + 4.0, 48.0, 36.0);
    } else {
        c2d.text(x + 30.0, y + 16.0, 0.30, theme::TEXT_SECONDARY, true, "WORLD");
    }

    let wname = truncate_chars(&inst.world_name, 18);
    c2d.text(x + 62.0, y + 6.0, 0.44, theme::TEXT_PRIMARY, false, &wname);
    draw_flag(c2d, x + 346.0, y + 9.0, inst.region);

    let room_owner = if !inst.room_display_name.is_empty() {
        format_room_owner_label(&inst.room_display_name, 14, ui)
    } else {
        ui.public_room.to_string()
    };
    let line2 = format!(
        "{} · {}/{} {} · {}",
        ui.access_label(inst.access_type),
        inst.n_users,
        inst.capacity,
        ui.unit_people,
        room_owner
    );
    c2d.text(x + 62.0, y + 24.0, 0.36, theme::TEXT_SECONDARY, false, &line2);
}

pub fn draw_unified_profile_top(
    c2d: &C2dRenderer,
    bar_title: &str,
    my_status: UserStatus,
    my_in_game: bool,
    avatar_key: &str,
    display_name: &str,
    pronouns: &str,
    status: UserStatus,
    status_desc: &str,
    in_game: bool,
    platform: Option<Platform>,
    languages: &[&'static str],
    badge_keys: &[String],
    world_inst: Option<&InstanceSummary>,
    tex_map: &HashMap<String, u32>,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);

    c2d.rect(0.0, 22.0, 400.0, 74.0, rgba(0x16, 0x20, 0x33, 0xFF));

    draw_avatar_circle(c2d, tex_map, avatar_key, 40.0, 60.0, 24.0);
    draw_status_dot(c2d, 58.0, 78.0, 5.5, status, in_game);

    c2d.text(74.0, 34.0, 0.54, theme::TEXT_PRIMARY, false, &truncate_chars(display_name, 16));
    if !pronouns.is_empty() {
        c2d.text(260.0, 38.0, 0.36, theme::TEXT_SECONDARY, false, &truncate_chars(pronouns, 12));
    }
    if let Some(p) = platform {
        draw_platform_icon(c2d, 372.0, 38.0, p);
    }

    draw_status_dot(c2d, 78.0, 62.0, 3.2, status, in_game);
    let st_label = ui.status_label(status);
    let st_str = if status_desc.is_empty() {
        st_label.to_string()
    } else {
        format!("{} · {}", st_label, truncate_chars(status_desc, 22))
    };
    c2d.text(86.0, 55.0, 0.39, status_color(status), false, &st_str);

    let mut lx = 74.0;
    for lg in languages.iter().take(4) {
        let text_w: f32 = lg
            .chars()
            .map(|c| if c.is_ascii() { 5.2 } else { 9.5 })
            .sum();
        let w = text_w + 12.0;
        c2d.rect(lx, 74.0, w, 15.0, theme::BG_ELEVATED);
        c2d.rect_outline(lx, 74.0, w, 15.0, 1.0, theme::BORDER_SUBTLE);
        c2d.text(lx + w / 2.0, 76.0, 0.34, theme::TEXT_PRIMARY, true, lg);
        lx += w + 5.0;
    }

    if in_game {
        if let Some(inst) = world_inst {
            draw_slim_world_card(c2d, inst, tex_map, lang);
        }
    }

    // 底部 4 枚 24×24 真实透明 PNG 徽章（固定 y=176，无框无字自然融入）
    for (i, bkey) in badge_keys.iter().take(4).enumerate() {
        let bx = 16.0 + (i as f32) * 34.0;
        if let Some(&slot) = tex_map.get(bkey) {
            c2d.draw_tex(slot, bx, 176.0, 24.0, 24.0);
        } else {
            c2d.circle(bx + 12.0, 188.0, 10.0, theme::BG_ELEVATED);
            c2d.text(bx + 12.0, 182.0, 0.36, rgba(0xF5, 0x9E, 0x0B, 0xFF), true, "*");
        }
    }

    draw_top_bar(c2d, bar_title, my_status, my_in_game);
}

pub fn render_rooms_tab(
    c2d: &C2dRenderer,
    friends: &[FriendSummary],
    loc_view: &FriendLocationView,
    instances: &HashMap<String, InstanceSummary>,
    tex_map: &HashMap<String, u32>,
    scroll: &DualScreenScroll,
    my_status: UserStatus,
    my_in_game: bool,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    let draw_room_list = |is_top: bool| {
        c2d.set_layer(0.4);
        let mut cursor_y = 8;
        for room in &loc_view.rooms {
            let rect_opt = if is_top {
                scroll.project_to_top_screen(cursor_y, ROOM_ITEM_H, 8)
            } else {
                scroll.project_to_bottom_screen(cursor_y, ROOM_ITEM_H, 8)
            };
            if let Some(r) = rect_opt {
                c2d.rect(r.x as f32, r.y as f32, r.width as f32, r.height as f32, theme::BG_SURFACE);
                c2d.rect_outline(r.x as f32, r.y as f32, r.width as f32, r.height as f32, 1.0, theme::BORDER_SUBTLE);

                // 严格 4:3 比例世界封面 (56x42)，零拉伸变形
                c2d.rect((r.x + 6) as f32, (r.y + 6) as f32, 56.0, 42.0, theme::BG_ELEVATED);
                let inst = instances.get(&room.location);
                if let Some(i) = inst {
                    let wkey = format!("wrld:{}", i.world_id);
                    if let Some(&slot) = tex_map.get(&wkey) {
                        c2d.draw_tex(slot, (r.x + 6) as f32, (r.y + 6) as f32, 56.0, 42.0);
                    }
                }

                let title = inst
                    .map(|i| truncate_chars(&i.world_name, 16))
                    .unwrap_or(Cow::Borrowed(ui.loading_world_info));
                c2d.text((r.x + 70) as f32, (r.y + 5) as f32, 0.42, theme::TEXT_PRIMARY, false, &title);

                draw_flag(c2d, (r.x + 70) as f32, (r.y + 23) as f32, room.region);
                let owner_text = inst
                    .filter(|i| !i.room_display_name.is_empty())
                    .map(|i| i.room_display_name.as_str())
                    .unwrap_or_else(|| {
                        room.friend_indices
                            .first()
                            .and_then(|&idx| friends.get(idx as usize))
                            .map(|f| f.display_name.as_str())
                            .unwrap_or(ui.friend_fallback)
                    });
                let sub = format!(
                    "{} · {}",
                    ui.access_label(room.access),
                    format_room_owner_label(owner_text, 13, ui)
                );
                c2d.text((r.x + 89) as f32, (r.y + 21) as f32, 0.34, theme::TEXT_SECONDARY, false, &sub);

                // 重叠圆形好友头像
                for (fi, &fidx) in room.friend_indices.iter().take(4).enumerate() {
                    if let Some(f) = friends.get(fidx as usize) {
                        let cx = (r.x + 78) as f32 + (fi as f32) * 14.0;
                        let cy = (r.y + 44) as f32;
                        draw_avatar_circle(c2d, tex_map, &format!("usr:{}", f.id), cx, cy, 8.0);
                    }
                }

                if let Some(i) = inst {
                    let cap = format!("{}/{}", i.n_users, i.capacity);
                    c2d.text((r.x + 266) as f32, (r.y + 37) as f32, 0.34, theme::TEXT_SECONDARY, false, &cap);
                }
            }
            cursor_y += ROOM_ITEM_STRIDE;
        }

        let other_rows = [
            (
                ui.other_private_rooms,
                format!("{} {}", loc_view.private_friends.len(), ui.unit_people),
                UserStatus::AskMe,
                true,
            ),
            (
                ui.other_web_active,
                format!("{} {}", loc_view.web_friends.len(), ui.unit_people),
                UserStatus::Active,
                false,
            ),
        ];
        for (lbl, cnt, st, in_game) in other_rows {
            let rect_opt = if is_top {
                scroll.project_to_top_screen(cursor_y, 34, 8)
            } else {
                scroll.project_to_bottom_screen(cursor_y, 34, 8)
            };
            if let Some(r) = rect_opt {
                c2d.rect(r.x as f32, r.y as f32, r.width as f32, r.height as f32, theme::BG_SURFACE);
                c2d.rect_outline(r.x as f32, r.y as f32, r.width as f32, r.height as f32, 1.0, theme::BORDER_SUBTLE);
                draw_status_dot(c2d, (r.x + 14) as f32, (r.y + 17) as f32, 4.0, st, in_game);
                c2d.text((r.x + 26) as f32, (r.y + 10) as f32, 0.40, theme::TEXT_PRIMARY, false, lbl);
                c2d.text((r.x + 260) as f32, (r.y + 10) as f32, 0.40, theme::ACCENT_CYAN, false, &cnt);
            }
            cursor_y += 40;
        }
    };

    c2d.begin_top(theme::BG_BASE);
    draw_room_list(true);
    draw_top_bar(c2d, ui.rooms_title, my_status, my_in_game);

    c2d.begin_bottom(theme::BG_BASE);
    draw_room_list(false);
    draw_bottom_nav_lang(c2d, 0, lang);
}

pub fn render_friends_tab(
    c2d: &C2dRenderer,
    friends: &[FriendSummary],
    instances: &HashMap<String, InstanceSummary>,
    tex_map: &HashMap<String, u32>,
    scroll: &DualScreenScroll,
    my_status: UserStatus,
    my_in_game: bool,
    status_hint: &str,
    active_cat: usize,
    fav_group_names: &[&str; 3],
    lang: AppLang,
) {
    let ui = ui_text(lang);
    let draw_list = |is_top: bool| {
        c2d.set_layer(0.4);
        for (i, f) in friends.iter().enumerate() {
            let item_y = 32 + (i as i32) * FRIEND_ITEM_STRIDE;
            let rect_opt = if is_top {
                scroll.project_to_top_screen(item_y, FRIEND_ITEM_H, 8)
            } else {
                scroll.project_to_bottom_screen(item_y, FRIEND_ITEM_H, 8)
            };
            if let Some(r) = rect_opt {
                c2d.rect(r.x as f32, r.y as f32, r.width as f32, r.height as f32, theme::BG_SURFACE);
                c2d.rect_outline(r.x as f32, r.y as f32, r.width as f32, r.height as f32, 1.0, theme::BORDER_SUBTLE);
                draw_avatar_circle(c2d, tex_map, &format!("usr:{}", f.id), (r.x + 19) as f32, (r.y + 19) as f32, 12.0);
                draw_status_dot(c2d, (r.x + 28) as f32, (r.y + 28) as f32, 4.0, f.status, f.is_in_game);
                c2d.text((r.x + 38) as f32, (r.y + 5) as f32, 0.44, theme::TEXT_PRIMARY, false, &truncate_chars(&f.display_name, 18));

                let sub = if f.status == UserStatus::Offline {
                    Cow::Borrowed(ui.status_offline)
                } else if !f.is_in_game {
                    Cow::Borrowed(ui.web_active)
                } else if f.location == "private" {
                    Cow::Borrowed(ui.private_room)
                } else if let Some(inst) = instances.get(&f.location) {
                    truncate_chars(&inst.world_name, 20)
                } else if !f.status_description.is_empty() {
                    truncate_chars(&f.status_description, 20)
                } else {
                    Cow::Borrowed(ui.status_label(f.status))
                };
                c2d.text((r.x + 38) as f32, (r.y + 21) as f32, 0.35, theme::TEXT_SECONDARY, false, &sub);
            }
        }
    };

    c2d.begin_top(theme::BG_BASE);
    draw_list(true);
    let title = if !status_hint.is_empty() {
        status_hint.to_string()
    } else {
        match active_cat {
            0 => format!("{}{}", friends.len(), ui.online_count_suffix),
            1 => format!("{}{} {}", ui.offline_friends_prefix, friends.len(), ui.unit_people),
            2 => format!("{} · {} {}", fav_group_names[0], friends.len(), ui.unit_people),
            3 => format!("{} · {} {}", fav_group_names[1], friends.len(), ui.unit_people),
            _ => format!("{} · {} {}", fav_group_names[2], friends.len(), ui.unit_people),
        }
    };
    draw_top_bar(c2d, &title, my_status, my_in_game);

    c2d.begin_bottom(theme::BG_BASE);
    draw_list(false);
    if friends.is_empty() {
        c2d.set_layer(0.5);
        let empty_msg = if active_cat == 1 {
            ui.loading_offline_friends
        } else {
            ui.empty_group_friends
        };
        c2d.text(160.0, 108.0, 0.42, theme::TEXT_SECONDARY, true, empty_msg);
    }

    // 下屏顶部分类胶囊筛选栏（在线 / 离线 / 3 个收藏分组，支持自定义分组名）
    c2d.set_layer(0.85);
    c2d.rect(0.0, 0.0, 320.0, 28.0, theme::BG_BASE);
    c2d.rect(0.0, 27.0, 320.0, 1.0, theme::BORDER_SUBTLE);
    let cats: [Cow<'_, str>; 5] = [
        Cow::Borrowed(ui.online_cat),
        Cow::Borrowed(ui.offline_cat),
        truncate_chars(fav_group_names[0], 6),
        truncate_chars(fav_group_names[1], 6),
        truncate_chars(fav_group_names[2], 6),
    ];
    for (ci, lbl) in cats.iter().enumerate() {
        let cx = 4.0 + (ci as f32) * 63.0;
        let active = ci == active_cat;
        c2d.rect(cx, 4.0, 60.0, 20.0, if active { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(
            cx,
            4.0,
            60.0,
            20.0,
            1.0,
            if active { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
        );
        c2d.text(
            cx + 30.0,
            7.0,
            0.34,
            if active { theme::ACCENT_CYAN } else { theme::TEXT_SECONDARY },
            true,
            lbl,
        );
    }

    draw_bottom_nav_lang(c2d, 1, lang);
}

pub fn render_notifications_tab(
    c2d: &C2dRenderer,
    notifs: &[NotificationItem],
    selected_idx: usize,
    my_status: UserStatus,
    my_in_game: bool,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);
    if let Some(n) = notifs.get(selected_idx) {
        c2d.rect(14.0, 34.0, 372.0, 174.0, theme::BG_SURFACE);
        c2d.rect_outline(14.0, 34.0, 372.0, 174.0, 1.0, theme::BORDER_FOCUS);
        c2d.text(26.0, 44.0, 0.50, theme::TEXT_PRIMARY, false, &truncate_chars(&n.title, 20));
        c2d.text(26.0, 68.0, 0.40, theme::ACCENT_CYAN, false, ui.notification_kind_label(n.kind));
        let msg = if n.message.is_empty() {
            ui.no_message_label.to_string()
        } else {
            truncate_chars(&n.message.replace('\n', " "), 48).into_owned()
        };
        c2d.text(26.0, 96.0, 0.40, theme::TEXT_SECONDARY, false, &msg);
        c2d.text(26.0, 182.0, 0.36, theme::TEXT_SECONDARY, false, ui.notification_hint);
    } else {
        c2d.text(200.0, 110.0, 0.48, theme::TEXT_SECONDARY, true, ui.no_notifications);
    }
    let title = format!(
        "{}{}{}",
        ui.notifications_title_prefix,
        notifs.len(),
        ui.notifications_title_suffix
    );
    draw_top_bar(c2d, &title, my_status, my_in_game);

    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    for (i, n) in notifs.iter().take(4).enumerate() {
        let y = 8.0 + (i as f32) * (NOTIF_ITEM_STRIDE as f32);
        let sel = i == selected_idx;
        c2d.rect(8.0, y, 304.0, NOTIF_ITEM_H as f32, if sel { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(
            8.0,
            y,
            304.0,
            NOTIF_ITEM_H as f32,
            if sel { 1.5 } else { 1.0 },
            if sel { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
        );
        c2d.text(16.0, y + 6.0, 0.42, theme::TEXT_PRIMARY, false, &truncate_chars(&n.title, 12));
        c2d.text(16.0, y + 24.0, 0.34, theme::TEXT_SECONDARY, false, ui.notification_kind_label(n.kind));

        let (can_ok, can_no, can_del) = n.kind.supported_actions();
        if can_ok {
            c2d.rect(230.0, y + 11.0, 22.0, 22.0, rgba(0x14, 0x3D, 0x28, 0xFF));
            c2d.rect_outline(230.0, y + 11.0, 22.0, 22.0, 1.0, rgba(0x51, 0xE5, 0x7E, 0xFF));
            c2d.text(241.0, y + 14.0, 0.36, rgba(0x51, 0xE5, 0x7E, 0xFF), true, ui.notif_action_ok);
        }
        if can_no {
            c2d.rect(256.0, y + 11.0, 22.0, 22.0, rgba(0x42, 0x17, 0x1B, 0xFF));
            c2d.rect_outline(256.0, y + 11.0, 22.0, 22.0, 1.0, rgba(0xEF, 0x44, 0x44, 0xFF));
            c2d.text(267.0, y + 14.0, 0.42, rgba(0xEF, 0x44, 0x44, 0xFF), true, ui.notif_action_no);
        }
        if can_del {
            c2d.rect(282.0, y + 11.0, 22.0, 22.0, theme::BG_ELEVATED);
            c2d.rect_outline(282.0, y + 11.0, 22.0, 22.0, 1.0, theme::BORDER_SUBTLE);
            c2d.text(293.0, y + 14.0, 0.36, theme::TEXT_SECONDARY, true, ui.notif_action_del);
        }
    }
    draw_bottom_nav_lang(c2d, 2, lang);
}

/// 将个人简介按宽度折成多行（兼顾换行符与长段落自动换行）
pub fn wrap_bio_lines(bio: &str, max_chars: usize, empty_text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in bio.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut cur = String::new();
        let mut cnt = 0usize;
        for ch in trimmed.chars() {
            let w = if ch.is_ascii() { 1 } else { 2 };
            if cnt + w > max_chars * 2 && !cur.is_empty() {
                lines.push(cur);
                cur = String::new();
                cnt = 0;
            }
            cur.push(ch);
            cnt += w;
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    if lines.is_empty() {
        lines.push(empty_text.to_string());
    }
    lines
}

/// 渲染 02b · 房间详情页（完全对齐 Figma v13：上屏国旗后展示世界支持平台图标；下屏可翻列表 + 底部固定操作栏）
pub fn render_room_detail(
    c2d: &C2dRenderer,
    room: &vrcds_store::rooms::RoomGroup,
    inst: Option<&InstanceSummary>,
    friends: &[FriendSummary],
    tex_map: &HashMap<String, u32>,
    scroll_y: i32,
    selected_idx: usize,
    my_status: UserStatus,
    my_in_game: bool,
    toast_msg: &str,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    // 1) 上屏：左侧严格 4:3 世界封面 (128x96，绝不拉伸) + 右侧世界名/国旗/支持平台/房主
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);

    // 顶部信息卡片底板 (y=30..138)
    c2d.rect(14.0, 30.0, 372.0, 108.0, theme::BG_SURFACE);
    c2d.rect_outline(14.0, 30.0, 372.0, 108.0, 1.0, theme::BORDER_SUBTLE);

    // 左侧严格 4:3 世界封面 (128x96)
    c2d.rect(20.0, 36.0, 128.0, 96.0, theme::BG_ELEVATED);
    c2d.rect_outline(20.0, 36.0, 128.0, 96.0, 1.0, theme::BORDER_SUBTLE);
    if let Some(i) = inst {
        if let Some(&slot) = tex_map.get(&format!("wrld:{}", i.world_id)) {
            c2d.draw_tex(slot, 20.0, 36.0, 128.0, 96.0);
        }
    }

    // 右侧世界名称 + 国旗 + 支持平台图标 + 房主
    let world_title = inst
        .map(|i| truncate_chars(&i.world_name, 13))
        .unwrap_or(Cow::Borrowed(ui.loading_world_info));
    c2d.text(158.0, 40.0, 0.52, theme::TEXT_PRIMARY, false, &world_title);

    // 第二行：国旗 + 世界支持的平台图标（Windows / Android / iOS）
    let region = inst.map(|i| i.region).unwrap_or(room.region);
    draw_flag(c2d, 158.0, 68.0, region);
    if let Some(i) = inst {
        let mut px = 180.0;
        if i.supports_windows {
            draw_platform_icon(c2d, px, 68.0, Platform::Windows);
            px += 15.0;
        }
        if i.supports_android {
            draw_platform_icon(c2d, px, 68.0, Platform::Android);
            px += 15.0;
        }
        if i.supports_ios {
            draw_platform_icon(c2d, px, 68.0, Platform::Ios);
        }
    }

    // 第三行：权限类型与房主名（不重复拼接“的房间”）
    let owner_name = inst
        .filter(|i| !i.room_display_name.is_empty())
        .map(|i| i.room_display_name.as_str())
        .unwrap_or_else(|| {
            room.friend_indices
                .first()
                .and_then(|&idx| friends.get(idx as usize))
                .map(|f| f.display_name.as_str())
                .unwrap_or(ui.friend_fallback)
        });
    c2d.text(158.0, 90.0, 0.38, theme::ACCENT_CYAN, false, ui.access_label(room.access));
    c2d.text(158.0, 108.0, 0.38, theme::TEXT_SECONDARY, false, &format_room_owner_label(owner_name, 14, ui));

    // 在线人数胶囊卡（不区分分端人数）
    c2d.rect(14.0, 148.0, 372.0, 34.0, theme::BG_SURFACE);
    c2d.rect_outline(14.0, 148.0, 372.0, 34.0, 1.0, theme::BORDER_SUBTLE);
    let pop = inst
        .map(|i| format!("{}{} / {}", ui.online_pop_prefix, i.n_users, i.capacity))
        .unwrap_or_else(|| ui.online_pop_loading.to_string());
    c2d.text(26.0, 157.0, 0.46, theme::TEXT_PRIMARY, false, &pop);
    c2d.text(
        244.0,
        158.0,
        0.42,
        theme::ACCENT_CYAN,
        false,
        &format!(
            "{}{}{}",
            ui.in_room_friends_prefix,
            room.friend_indices.len(),
            ui.in_room_friends_suffix
        ),
    );

    if !toast_msg.is_empty() {
        c2d.rect(14.0, 194.0, 372.0, 28.0, theme::BG_SELECTED);
        c2d.rect_outline(14.0, 194.0, 372.0, 28.0, 1.0, theme::BORDER_FOCUS);
        c2d.text(200.0, 200.0, 0.42, theme::ACCENT_CYAN, true, toast_msg);
    } else {
        c2d.text(14.0, 198.0, 0.36, theme::TEXT_SECONDARY, false, ui.room_detail_hint1);
        c2d.text(14.0, 214.0, 0.36, theme::TEXT_SECONDARY, false, ui.room_detail_hint2);
    }

    draw_top_bar(c2d, ui.room_detail_title, my_status, my_in_game);

    // 2) 下屏：顶部标题 + 可滚动房内好友列表 + 底部固定操作栏
    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    for (i, &fidx) in room.friend_indices.iter().enumerate() {
        let Some(f) = friends.get(fidx as usize) else { continue };
        let y = 32.0 + (i as f32) * 48.0 - (scroll_y as f32);
        if y + 42.0 < 24.0 || y > 202.0 {
            continue;
        }
        let sel = i == selected_idx;
        c2d.rect(8.0, y, 304.0, 42.0, if sel { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(
            8.0,
            y,
            304.0,
            42.0,
            if sel { 1.5 } else { 1.0 },
            if sel { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
        );
        draw_avatar_circle(c2d, tex_map, &format!("usr:{}", f.id), 28.0, y + 21.0, 13.0);
        draw_status_dot(c2d, 38.0, y + 31.0, 3.8, f.status, f.is_in_game);
        c2d.text(50.0, y + 5.0, 0.44, theme::TEXT_PRIMARY, false, &truncate_chars(&f.display_name, 16));
        let line2 = if !f.status_description.is_empty() {
            truncate_chars(&f.status_description, 22)
        } else {
            Cow::Borrowed(ui.status_label(f.status))
        };
        c2d.text(50.0, y + 23.0, 0.34, theme::TEXT_SECONDARY, false, &line2);
        c2d.text(298.0, y + 12.0, 0.46, theme::TEXT_SECONDARY, true, ">");
    }

    // 顶栏硬遮罩
    c2d.set_layer(0.85);
    c2d.rect(0.0, 0.0, 320.0, 26.0, theme::BG_SURFACE);
    c2d.rect(0.0, 25.0, 320.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(
        10.0,
        5.0,
        0.42,
        theme::TEXT_PRIMARY,
        false,
        &format!("{} ({})", ui.in_room_friends_header, room.friend_indices.len()),
    );

    // 底部固定操作栏 (y=200..240)
    c2d.rect(0.0, 200.0, 320.0, 40.0, theme::BG_SURFACE);
    c2d.rect(0.0, 200.0, 320.0, 1.0, theme::BORDER_SUBTLE);

    // 按钮 1：‹ 返回 (x=8..84, y=206..234)
    c2d.rect(8.0, 206.0, 76.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(8.0, 206.0, 76.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(46.0, 212.0, 0.40, theme::TEXT_PRIMARY, true, ui.btn_back);

    // 按钮 2：邀请自己加入 (x=92..236, y=206..234)
    c2d.rect(92.0, 206.0, 144.0, 28.0, theme::BG_SELECTED);
    c2d.rect_outline(92.0, 206.0, 144.0, 28.0, 1.2, theme::BORDER_FOCUS);
    c2d.text(164.0, 212.0, 0.42, theme::ACCENT_CYAN, true, ui.invite_self_btn);

    // 按钮 3：刷新 (x=244..312, y=206..234)
    c2d.rect(244.0, 206.0, 68.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(244.0, 206.0, 68.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(278.0, 212.0, 0.40, theme::TEXT_PRIMARY, true, ui.btn_refresh);
}

/// 渲染「其他在线玩家 · 私人房间 / 网页端活跃」子列表页（复用 02b 固定底栏结构，点好友进 03b 详情）
pub fn render_group_friends(
    c2d: &C2dRenderer,
    title: &str,
    subtitle: &str,
    indices: &[u16],
    friends: &[FriendSummary],
    tex_map: &HashMap<String, u32>,
    scroll_y: i32,
    selected_idx: usize,
    my_status: UserStatus,
    my_in_game: bool,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);
    c2d.rect(14.0, 42.0, 372.0, 86.0, theme::BG_SURFACE);
    c2d.rect_outline(14.0, 42.0, 372.0, 86.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(28.0, 56.0, 0.56, theme::TEXT_PRIMARY, false, title);
    c2d.text(
        28.0,
        86.0,
        0.42,
        theme::ACCENT_CYAN,
        false,
        &format!("{}{}{}", ui.group_online_prefix, indices.len(), ui.group_online_suffix),
    );
    c2d.text(28.0, 108.0, 0.36, theme::TEXT_SECONDARY, false, subtitle);
    c2d.text(14.0, 152.0, 0.38, theme::TEXT_SECONDARY, false, ui.group_friends_hint);
    draw_top_bar(c2d, title, my_status, my_in_game);

    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    for (i, &fidx) in indices.iter().enumerate() {
        let Some(f) = friends.get(fidx as usize) else { continue };
        let y = 32.0 + (i as f32) * 48.0 - (scroll_y as f32);
        if y + 42.0 < 24.0 || y > 202.0 {
            continue;
        }
        let sel = i == selected_idx;
        c2d.rect(8.0, y, 304.0, 42.0, if sel { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(
            8.0,
            y,
            304.0,
            42.0,
            if sel { 1.5 } else { 1.0 },
            if sel { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
        );
        draw_avatar_circle(c2d, tex_map, &format!("usr:{}", f.id), 28.0, y + 21.0, 13.0);
        draw_status_dot(c2d, 38.0, y + 31.0, 3.8, f.status, f.is_in_game);
        c2d.text(50.0, y + 5.0, 0.44, theme::TEXT_PRIMARY, false, &truncate_chars(&f.display_name, 16));
        let line2 = if !f.status_description.is_empty() {
            truncate_chars(&f.status_description, 22)
        } else {
            Cow::Borrowed(ui.status_label(f.status))
        };
        c2d.text(50.0, y + 23.0, 0.34, theme::TEXT_SECONDARY, false, &line2);
        c2d.text(298.0, y + 12.0, 0.46, theme::TEXT_SECONDARY, true, ">");
    }

    c2d.set_layer(0.85);
    c2d.rect(0.0, 0.0, 320.0, 26.0, theme::BG_SURFACE);
    c2d.rect(0.0, 25.0, 320.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(10.0, 5.0, 0.42, theme::TEXT_PRIMARY, false, &format!("{title} ({})", indices.len()));

    // 底部固定返回栏
    c2d.rect(0.0, 200.0, 320.0, 40.0, theme::BG_SURFACE);
    c2d.rect(0.0, 200.0, 320.0, 1.0, theme::BORDER_SUBTLE);
    c2d.rect(96.0, 206.0, 128.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(96.0, 206.0, 128.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(160.0, 212.0, 0.42, theme::TEXT_PRIMARY, true, ui.back_to_playing_btn);
}

/// 渲染 03b · 好友详情下屏（含简介超 4 行折叠/展开 + 底部固定返回按钮）
pub fn render_friend_detail_bottom(
    c2d: &C2dRenderer,
    prof: Option<&ProfileOverview>,
    load_failed: bool,
    bio_expanded: bool,
    scroll_y: i32,
    lang: AppLang,
) -> (Option<f32>, i32) {
    let ui = ui_text(lang);
    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    let base_y = 8.0 - (scroll_y as f32);

    let bio_raw = match prof {
        Some(p) if !p.bio.trim().is_empty() => p.bio.as_str(),
        Some(_) => ui.no_bio,
        None if load_failed => ui.bio_load_failed,
        None => ui.loading_friend_bio,
    };
    let lines = wrap_bio_lines(bio_raw, 25, ui.no_bio);
    let has_more = lines.len() > 4;
    let shown_count = if bio_expanded { lines.len().min(16) } else { lines.len().min(4) };
    let card_h = 34.0 + (shown_count as f32) * 16.0 + if has_more { 30.0 } else { 12.0 };

    c2d.rect(9.0, base_y, 302.0, card_h, theme::BG_SURFACE);
    c2d.rect_outline(9.0, base_y, 302.0, card_h, 1.0, if bio_expanded { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE });
    c2d.text(18.0, base_y + 8.0, 0.44, theme::TEXT_PRIMARY, false, ui.bio_section_title);

    for (li, line) in lines.iter().take(shown_count).enumerate() {
        c2d.text(18.0, base_y + 28.0 + (li as f32) * 16.0, 0.37, theme::TEXT_SECONDARY, false, line);
    }

    let mut toggle_btn_y = None;
    if has_more {
        let by = base_y + 32.0 + (shown_count as f32) * 16.0;
        c2d.text(
            18.0,
            by + 4.0,
            0.34,
            theme::TEXT_SECONDARY,
            false,
            &format!("{}{}{}", ui.lines_total_prefix, lines.len(), ui.lines_total_suffix),
        );
        c2d.rect(222.0, by, 80.0, 22.0, if bio_expanded { theme::BG_SELECTED } else { theme::BG_ELEVATED });
        c2d.rect_outline(222.0, by, 80.0, 22.0, 1.0, theme::BORDER_FOCUS);
        c2d.text(
            262.0,
            by + 4.0,
            0.36,
            theme::ACCENT_CYAN,
            true,
            if bio_expanded { ui.collapse_btn } else { ui.expand_btn },
        );
        toggle_btn_y = Some(by);
    }

    // 底部固定返回栏
    c2d.set_layer(0.85);
    c2d.rect(0.0, 200.0, 320.0, 40.0, theme::BG_SURFACE);
    c2d.rect(0.0, 200.0, 320.0, 1.0, theme::BORDER_SUBTLE);
    c2d.rect(96.0, 206.0, 128.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(96.0, 206.0, 128.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(160.0, 212.0, 0.42, theme::TEXT_PRIMARY, true, ui.btn_back);

    let max_scroll = ((card_h as i32) + 24 - 200).max(0);
    (toggle_btn_y, max_scroll)
}

pub fn render_my_tab(
    c2d: &C2dRenderer,
    brief: Option<&CurrentUserBrief>,
    profile: Option<&ProfileOverview>,
    instances: &HashMap<String, InstanceSummary>,
    tex_map: &HashMap<String, u32>,
    link_qr: Option<(&QrCode, &str)>,
    my_scroll_y: i32,
    bio_expanded: bool,
    lang: AppLang,
) -> (Option<f32>, f32, i32) {
    let ui = ui_text(lang);
    let my_status = brief.map(|b| b.status).unwrap_or(UserStatus::AskMe);
    let my_in_game = brief.map(|b| b.is_in_game).unwrap_or(false);
    let name = brief
        .map(|b| b.display_name.as_str())
        .or_else(|| profile.map(|p| p.display_name.as_str()))
        .unwrap_or(ui.loading);
    let pronouns = profile.map(|p| p.pronouns.as_str()).unwrap_or("");
    let desc = brief.map(|b| b.status_description.as_str()).unwrap_or("");
    let langs: &[&'static str] = profile.map(|p| p.languages.as_slice()).unwrap_or(&[]);
    let badge_keys: Vec<String> = profile
        .map(|p| {
            p.showcased_badges
                .iter()
                .enumerate()
                .map(|(i, _)| format!("bdg:{i}"))
                .collect()
        })
        .unwrap_or_default();
    let my_world = brief.and_then(|b| instances.get(&b.location));

    if let Some((qr, full_url)) = link_qr {
        c2d.begin_top(theme::BG_BASE);
        c2d.set_layer(0.4);
        // 居中绘制稍紧凑的二维码，为下方完整链接留足空间
        let qr_box: f32 = 126.0;
        let qr_x: f32 = (400.0 - qr_box) / 2.0;
        let qr_y: f32 = 34.0;
        c2d.rect(qr_x, qr_y, qr_box, qr_box, theme::QR_LIGHT);
        let n = qr.width() as usize;
        if n > 0 {
            let pad = 7.0f32;
            let cell = ((qr_box - pad * 2.0) / (n as f32)).floor().max(1.0);
            let actual = cell * (n as f32);
            let ox = qr_x + (qr_box - actual) / 2.0;
            let oy = qr_y + (qr_box - actual) / 2.0;
            for r in 0..n {
                for c in 0..n {
                    if qr[(c, r)] == qrcode::Color::Dark {
                        c2d.rect(ox + (c as f32) * cell, oy + (r as f32) * cell, cell, cell, theme::QR_DARK);
                    }
                }
            }
        }
        // 在二维码下方展示完整 URL（超长自动折 2 行，完整可读）
        let chars: Vec<char> = full_url.chars().collect();
        if chars.len() <= 44 {
            c2d.text(200.0, 170.0, 0.36, theme::ACCENT_CYAN, true, full_url);
        } else {
            let l1: String = chars[..44].iter().collect();
            let l2: String = chars[44..chars.len().min(88)].iter().collect();
            c2d.text(200.0, 166.0, 0.34, theme::ACCENT_CYAN, true, &l1);
            c2d.text(200.0, 182.0, 0.34, theme::ACCENT_CYAN, true, &l2);
        }
        c2d.text(200.0, 206.0, 0.38, theme::TEXT_SECONDARY, true, ui.social_link_hint);
        draw_top_bar(c2d, ui.social_links_title, my_status, my_in_game);
    } else {
        draw_unified_profile_top(
            c2d,
            ui.my_profile_title,
            my_status,
            my_in_game,
            "me:avatar",
            name,
            pronouns,
            my_status,
            desc,
            my_in_game,
            None,
            langs,
            &badge_keys,
            my_world,
            tex_map,
            lang,
        );
    }

    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    let base_y = 8.0 - (my_scroll_y as f32);

    let bio_raw = profile.map(|p| p.bio.as_str()).unwrap_or(ui.loading_my_bio);
    let lines = wrap_bio_lines(bio_raw, 25, ui.no_bio);
    let has_more = lines.len() > 4;
    let shown_count = if bio_expanded { lines.len().min(16) } else { lines.len().min(4) };
    let text_h = (shown_count as f32) * 16.0;
    let toggle_h = if has_more { 28.0 } else { 6.0 };
    let links_y = base_y + 32.0 + text_h + toggle_h;
    let card_h = (links_y - base_y) + 38.0;

    c2d.rect(9.0, base_y, 302.0, card_h, theme::BG_SURFACE);
    c2d.rect_outline(9.0, base_y, 302.0, card_h, 1.0, if bio_expanded { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE });
    c2d.text(18.0, base_y + 8.0, 0.44, theme::TEXT_PRIMARY, false, ui.bio_section_title);

    for (line_idx, line) in lines.iter().take(shown_count).enumerate() {
        c2d.text(
            18.0,
            base_y + 28.0 + (line_idx as f32) * 16.0,
            0.37,
            theme::TEXT_SECONDARY,
            false,
            line,
        );
    }

    let mut toggle_btn_y = None;
    if has_more {
        let by = base_y + 30.0 + text_h;
        c2d.text(
            18.0,
            by + 4.0,
            0.34,
            theme::TEXT_SECONDARY,
            false,
            &format!("{}{}{}", ui.lines_total_prefix, lines.len(), ui.lines_total_suffix),
        );
        c2d.rect(222.0, by, 80.0, 22.0, if bio_expanded { theme::BG_SELECTED } else { theme::BG_ELEVATED });
        c2d.rect_outline(222.0, by, 80.0, 22.0, 1.0, theme::BORDER_FOCUS);
        c2d.text(
            262.0,
            by + 4.0,
            0.36,
            theme::ACCENT_CYAN,
            true,
            if bio_expanded { ui.collapse_btn } else { ui.expand_btn },
        );
        toggle_btn_y = Some(by);
    }

    c2d.rect(18.0, links_y, 284.0, 1.0, theme::BORDER_SUBTLE);
    if let Some(p) = profile {
        for (idx, link) in p.bio_links.iter().take(6).enumerate() {
            let lx = 18.0 + (idx as f32) * 32.0;
            let ly = links_y + 7.0;
            let key = social_icon_key(link);
            if let Some(&slot) = tex_map.get(key) {
                c2d.draw_tex(slot, lx, ly, 24.0, 24.0);
            } else {
                c2d.circle(lx + 12.0, ly + 12.0, 12.0, theme::BG_ELEVATED);
            }
        }
    }

    let foot_y = base_y + card_h + 12.0;
    c2d.rect(9.0, foot_y, 146.0, 36.0, theme::BG_ELEVATED);
    c2d.rect_outline(9.0, foot_y, 146.0, 36.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(82.0, foot_y + 10.0, 0.46, theme::TEXT_PRIMARY, true, ui.settings_btn);

    c2d.rect(165.0, foot_y, 146.0, 36.0, rgba(0x3D, 0x14, 0x1A, 0xFF));
    c2d.rect_outline(165.0, foot_y, 146.0, 36.0, 1.2, rgba(0xEF, 0x44, 0x44, 0xFF));
    c2d.text(238.0, foot_y + 10.0, 0.46, rgba(0xEF, 0x44, 0x44, 0xFF), true, ui.logout_btn);

    c2d.set_layer(0.75);
    c2d.circle(292.0, 182.0, 17.0, theme::ACCENT_CYAN);
    // 矢量绘制 45° 铅笔图标（替换原“编”字）
    c2d.line(286.0, 188.0, 297.0, 177.0, 4.2, theme::BG_BASE);
    c2d.line(284.5, 189.5, 287.5, 186.5, 2.2, theme::BG_BASE);
    c2d.line(295.0, 175.0, 299.0, 179.0, 1.4, theme::ACCENT_CYAN);
    c2d.line(284.0, 190.5, 299.0, 190.5, 1.5, theme::BG_BASE);

    draw_bottom_nav_lang(c2d, 3, lang);

    let max_scroll = ((card_h as i32) + 72 - BOTTOM_LIST_VIEWPORT_H).max(0);
    (toggle_btn_y, links_y, max_scroll)
}

/// 渲染 01b · 账号密码登录页（上屏替换二维码显示明文用户名 + 隐藏密码；下屏点击弹软键盘与登录）
pub fn render_password_login(
    c2d: &C2dRenderer,
    username: &str,
    password_len: usize,
    selected_btn: usize,
    status_msg: &str,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);
    c2d.rect(0.0, 0.0, 400.0, 26.0, theme::BG_SURFACE);
    c2d.rect(0.0, 26.0, 400.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(14.0, 5.0, 0.46, theme::TEXT_PRIMARY, false, ui.password_login_title);

    // 用户名输入框（明文显示）
    let u_focus = selected_btn == 0;
    c2d.rect(36.0, 46.0, 328.0, 54.0, if u_focus { theme::BG_SELECTED } else { theme::BG_SURFACE });
    c2d.rect_outline(36.0, 46.0, 328.0, 54.0, if u_focus { 1.5 } else { 1.0 }, if u_focus { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE });
    c2d.text(48.0, 53.0, 0.36, theme::ACCENT_CYAN, false, ui.username_or_email_label);
    let u_disp = if username.is_empty() {
        ui.username_empty_placeholder
    } else {
        username
    };
    c2d.text(
        48.0,
        72.0,
        0.48,
        if username.is_empty() { theme::TEXT_SECONDARY } else { theme::TEXT_PRIMARY },
        false,
        &truncate_chars(u_disp, 26),
    );

    // 密码输入框（隐藏显示）
    let p_focus = selected_btn == 1;
    c2d.rect(36.0, 114.0, 328.0, 54.0, if p_focus { theme::BG_SELECTED } else { theme::BG_SURFACE });
    c2d.rect_outline(36.0, 114.0, 328.0, 54.0, if p_focus { 1.5 } else { 1.0 }, if p_focus { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE });
    c2d.text(48.0, 121.0, 0.36, theme::TEXT_SECONDARY, false, ui.password_label_hidden);
    let p_disp = if password_len == 0 {
        ui.not_entered.to_string()
    } else {
        "*".repeat(password_len.min(20))
    };
    c2d.text(
        48.0,
        140.0,
        0.50,
        if password_len == 0 { theme::TEXT_SECONDARY } else { theme::TEXT_PRIMARY },
        false,
        &p_disp,
    );

    let hint = if !status_msg.is_empty() {
        status_msg
    } else {
        ui.two_factor_hint
    };
    c2d.text(200.0, 194.0, 0.38, theme::TEXT_SECONDARY, true, &truncate_chars(hint, 48));

    // 下屏操作按钮
    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    let rows = [
        (
            18.0f32,
            ui.username_input_label,
            if username.is_empty() { ui.tap_to_input } else { ui.filled },
        ),
        (
            68.0f32,
            ui.password_input_label,
            if password_len == 0 { ui.tap_to_input } else { ui.filled },
        ),
    ];
    for (i, (y, lbl, st)) in rows.iter().enumerate() {
        let act = selected_btn == i;
        c2d.rect(20.0, *y, 280.0, 40.0, if act { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(20.0, *y, 280.0, 40.0, if act { 1.5 } else { 1.0 }, if act { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE });
        c2d.text(32.0, *y + 11.0, 0.45, if act { theme::ACCENT_CYAN } else { theme::TEXT_PRIMARY }, false, lbl);
        c2d.text(266.0, *y + 13.0, 0.36, theme::TEXT_SECONDARY, true, st);
    }

    // 主登录按钮
    let login_act = selected_btn == 2;
    c2d.rect(20.0, 122.0, 280.0, 42.0, theme::ACCENT_CYAN);
    if login_act {
        c2d.rect_outline(18.0, 120.0, 284.0, 46.0, 2.0, theme::TEXT_PRIMARY);
    }
    c2d.text(160.0, 134.0, 0.50, theme::BG_BASE, true, ui.login_vrchat_btn);

    // 返回扫码登录胶囊
    c2d.rect(96.0, 194.0, 128.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(96.0, 194.0, 128.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(160.0, 200.0, 0.40, theme::TEXT_PRIMARY, true, ui.back_to_qr_login_btn);
}

/// 渲染 05c · 编辑状态与签名页（上屏实时预览；下屏左四色状态灯 + 右状态语输入框 + 底保存/取消）
pub fn render_edit_status(
    c2d: &C2dRenderer,
    my_brief: Option<&CurrentUserBrief>,
    edit_status: UserStatus,
    edit_desc: &str,
    tex_map: &HashMap<String, u32>,
    lang: AppLang,
) {
    let ui = ui_text(lang);
    let my_in_game = my_brief.map(|b| b.is_in_game).unwrap_or(false);
    let my_name = my_brief.map(|b| b.display_name.as_str()).unwrap_or(ui.vrchat_user_fallback);

    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);
    draw_top_bar(c2d, ui.status_preview_title, edit_status, my_in_game);

    c2d.set_layer(0.4);
    c2d.rect(24.0, 52.0, 352.0, 118.0, theme::BG_SURFACE);
    c2d.rect_outline(24.0, 52.0, 352.0, 118.0, 1.5, theme::BORDER_FOCUS);
    draw_avatar_circle(c2d, tex_map, "me:avatar", 74.0, 111.0, 30.0);
    draw_status_dot(c2d, 96.0, 133.0, 7.0, edit_status, my_in_game);

    c2d.text(122.0, 70.0, 0.56, theme::TEXT_PRIMARY, false, &truncate_chars(my_name, 16));
    let st_col = status_color(edit_status);
    c2d.circle(127.0, 104.0, 4.5, st_col);
    c2d.text(138.0, 96.0, 0.44, st_col, false, ui.status_label(edit_status));
    let desc_show = if edit_desc.is_empty() { ui.no_status_desc } else { edit_desc };
    c2d.text(122.0, 122.0, 0.42, theme::TEXT_SECONDARY, false, &truncate_chars(desc_show, 20));
    c2d.text(200.0, 194.0, 0.38, theme::TEXT_SECONDARY, true, ui.edit_status_hint);

    // 下屏：左 4 色灯 + 右状态语框 + 底取消/保存
    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    c2d.text(12.0, 10.0, 0.44, theme::TEXT_PRIMARY, false, ui.choose_status_title);

    let lights = [
        (UserStatus::JoinMe, ui.status_join_me),
        (UserStatus::Active, ui.status_online),
        (UserStatus::AskMe, ui.status_ask_me),
        (UserStatus::Busy, ui.status_busy),
    ];
    for (i, (st, lbl)) in lights.iter().enumerate() {
        let y = 36.0 + (i as f32) * 38.0;
        let act = *st == edit_status;
        let col = status_color(*st);
        c2d.rect(12.0, y, 128.0, 32.0, if act { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(12.0, y, 128.0, 32.0, if act { 1.5 } else { 1.0 }, if act { col } else { theme::BORDER_SUBTLE });
        c2d.circle(26.0, y + 16.0, 5.5, col);
        c2d.text(38.0, y + 8.0, 0.38, if act { theme::TEXT_PRIMARY } else { theme::TEXT_SECONDARY }, false, lbl);
    }

    // 右侧状态语输入框（点击弹软键盘）
    c2d.rect(150.0, 36.0, 158.0, 146.0, theme::BG_SURFACE);
    c2d.rect_outline(150.0, 36.0, 158.0, 146.0, 1.5, theme::BORDER_FOCUS);
    c2d.text(160.0, 44.0, 0.40, theme::ACCENT_CYAN, false, ui.status_desc_input_title);
    let lines = wrap_bio_lines(
        if edit_desc.is_empty() { ui.status_desc_placeholder } else { edit_desc },
        10,
        ui.no_status_desc,
    );
    for (li, line) in lines.iter().take(4).enumerate() {
        c2d.text(160.0, 68.0 + (li as f32) * 18.0, 0.38, theme::TEXT_PRIMARY, false, line);
    }
    c2d.rect(162.0, 150.0, 134.0, 22.0, theme::BG_ELEVATED);
    c2d.text(229.0, 154.0, 0.34, theme::TEXT_SECONDARY, true, ui.tap_open_keyboard);

    // 底部操作栏
    c2d.rect(12.0, 196.0, 142.0, 32.0, theme::BG_ELEVATED);
    c2d.rect_outline(12.0, 196.0, 142.0, 32.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(83.0, 204.0, 0.42, theme::TEXT_PRIMARY, true, ui.btn_cancel);

    c2d.rect(166.0, 196.0, 142.0, 32.0, theme::ACCENT_CYAN);
    c2d.text(237.0, 204.0, 0.42, theme::BG_BASE, true, ui.btn_save_changes);
}

/// 渲染 07 · 设置页面（上屏高清预编 SVG Logo + VRCDS + 版本号；下屏语言切换 + 精确缓存大小清理 + 开源许可证入口）
pub fn render_settings(
    c2d: &C2dRenderer,
    lang: AppLang,
    cache_size_label: &str,
    toast: &str,
    tex_map: &HashMap<String, u32>,
) {
    let ui = ui_text(lang);
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);

    // 上屏居中渲染由 vrcds_icon.svg 高清预编的抗锯齿圆角 Logo 纹理（80×80）
    if let Some(&slot) = tex_map.get("app:logo") {
        c2d.draw_tex(slot, 160.0, 38.0, 80.0, 80.0);
    } else {
        c2d.rect(160.0, 38.0, 80.0, 80.0, rgba(0xFF, 0xFF, 0xFF, 0xFF));
    }

    c2d.text(200.0, 134.0, 0.72, theme::TEXT_PRIMARY, true, "VRCDS");
    c2d.text(200.0, 166.0, 0.44, theme::TEXT_SECONDARY, true, "v0.1.0");
    if !toast.is_empty() {
        c2d.text(200.0, 202.0, 0.40, theme::ACCENT_CYAN, true, toast);
    }

    // 下屏：语言切换 + 清除图片缓存（显示具体 KB/MB 大小）+ 开源许可证入口 + 返回我的
    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);

    // 语言卡片
    c2d.rect(14.0, 12.0, 292.0, 90.0, theme::BG_SURFACE);
    c2d.rect_outline(14.0, 12.0, 292.0, 90.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(24.0, 19.0, 0.42, theme::TEXT_PRIMARY, false, ui.language_section_title);

    let lang_items = [
        (AppLang::ZhCn, "简体中文", 24.0f32, 42.0f32),
        (AppLang::ZhTw, "繁體中文", 164.0f32, 42.0f32),
        (AppLang::En, "English", 24.0f32, 70.0f32),
        (AppLang::Ja, "日本語", 164.0f32, 70.0f32),
    ];
    for (l, lbl, x, y) in lang_items {
        let act = l == lang;
        c2d.rect(x, y, 132.0, 23.0, if act { theme::BG_SELECTED } else { theme::BG_ELEVATED });
        c2d.rect_outline(x, y, 132.0, 23.0, if act { 1.5 } else { 1.0 }, if act { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE });
        c2d.text(x + 66.0, y + 4.0, 0.38, if act { theme::ACCENT_CYAN } else { theme::TEXT_PRIMARY }, true, lbl);
    }

    // 清除图片缓存按钮（右侧精确显示当前缓存大小 KB/MB）
    c2d.rect(14.0, 112.0, 292.0, 36.0, rgba(0x3D, 0x1D, 0x25, 0xFF));
    c2d.rect_outline(14.0, 112.0, 292.0, 36.0, 1.0, rgba(0xE5, 0x4A, 0x5D, 0xFF));
    c2d.text(26.0, 122.0, 0.44, theme::TEXT_PRIMARY, false, ui.clear_cache_btn);
    c2d.text(266.0, 124.0, 0.38, rgba(0xE5, 0x4A, 0x5D, 0xFF), true, cache_size_label);

    // 开源许可证入口按钮
    c2d.rect(14.0, 156.0, 292.0, 36.0, theme::BG_SURFACE);
    c2d.rect_outline(14.0, 156.0, 292.0, 36.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(26.0, 166.0, 0.44, theme::TEXT_PRIMARY, false, ui.licenses_btn);
    c2d.text(286.0, 165.0, 0.46, theme::TEXT_SECONDARY, false, ">");

    // 返回我的胶囊
    c2d.rect(108.0, 202.0, 104.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(108.0, 202.0, 104.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(160.0, 208.0, 0.40, theme::TEXT_PRIMARY, true, ui.back_to_my_btn);
}

/// 渲染 07b · 开源许可证子页面（下屏可点击项目列表；上屏完整许可证正文支持摇杆/十字键上下翻页）
pub fn render_licenses(c2d: &C2dRenderer, selected_idx: usize, scroll_y: i32, lang: AppLang) -> i32 {
    let ui = ui_text(lang);
    let entry = &OPEN_SOURCE_LICENSES[selected_idx.min(OPEN_SOURCE_LICENSES.len() - 1)];

    // 将许可证原文按 400px 宽度折行（保留段落空行）
    let mut lines: Vec<String> = Vec::new();
    for raw in entry.text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in trimmed.split_whitespace() {
            if !cur.is_empty() && cur.len() + 1 + word.len() > 46 {
                lines.push(cur);
                cur = String::from(word);
            } else {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(word);
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }

    const LINE_H: i32 = 15;
    let total_h = (lines.len() as i32) * LINE_H + 16;
    let view_h = 204;
    let max_scroll = (total_h - view_h).max(0);

    // 上屏：完整许可证正文 + 右侧滚动条 + 顶部硬遮罩标题栏
    c2d.begin_top(theme::BG_BASE);
    c2d.set_layer(0.4);
    for (i, line) in lines.iter().enumerate() {
        let y = 34 + (i as i32) * LINE_H - scroll_y;
        if y + LINE_H >= 26 && y <= 240 && !line.is_empty() {
            c2d.text(14.0, y as f32, 0.35, theme::TEXT_SECONDARY, false, line);
        }
    }

    // 右侧滚动条
    c2d.set_layer(0.6);
    c2d.rect(390.0, 34.0, 4.0, 198.0, theme::BG_SURFACE);
    let thumb_h = if max_scroll == 0 {
        198.0
    } else {
        ((view_h as f32 / total_h as f32) * 198.0).clamp(26.0, 180.0)
    };
    let thumb_y = if max_scroll == 0 {
        34.0
    } else {
        34.0 + ((scroll_y as f32 / max_scroll as f32) * (198.0 - thumb_h))
    };
    c2d.rect(390.0, thumb_y, 4.0, thumb_h, theme::ACCENT_CYAN);

    // 顶部硬遮罩标题栏
    c2d.set_layer(0.85);
    c2d.rect(0.0, 0.0, 400.0, 27.0, theme::BG_SURFACE);
    c2d.rect(0.0, 27.0, 400.0, 1.0, theme::BORDER_SUBTLE);
    let hdr_left = format!("{} · {}", entry.name, entry.license);
    c2d.text(12.0, 6.0, 0.40, theme::ACCENT_CYAN, false, &truncate_chars(&hdr_left, 28));
    c2d.text(286.0, 7.0, 0.33, theme::TEXT_SECONDARY, false, ui.licenses_scroll_hint);

    // 下屏：可点击开源项目与版权列表（7 项紧凑排布，底部留足返回栏）
    c2d.begin_bottom(theme::BG_BASE);
    c2d.set_layer(0.4);
    for (i, item) in OPEN_SOURCE_LICENSES.iter().enumerate() {
        let y = 8.0 + (i as f32) * 27.0;
        let act = i == selected_idx;
        c2d.rect(12.0, y, 296.0, 23.0, if act { theme::BG_SELECTED } else { theme::BG_SURFACE });
        c2d.rect_outline(
            12.0,
            y,
            296.0,
            23.0,
            if act { 1.5 } else { 1.0 },
            if act { theme::BORDER_FOCUS } else { theme::BORDER_SUBTLE },
        );
        c2d.text(
            22.0,
            y + 4.5,
            0.36,
            if act { theme::ACCENT_CYAN } else { theme::TEXT_PRIMARY },
            false,
            &truncate_chars(item.name, 22),
        );
        c2d.text(258.0, y + 5.5, 0.30, theme::TEXT_SECONDARY, true, item.license);
    }

    c2d.set_layer(0.85);
    c2d.rect(0.0, 198.0, 320.0, 42.0, theme::BG_BASE);
    c2d.rect(108.0, 204.0, 104.0, 28.0, theme::BG_ELEVATED);
    c2d.rect_outline(108.0, 204.0, 104.0, 28.0, 1.0, theme::BORDER_SUBTLE);
    c2d.text(160.0, 210.0, 0.40, theme::TEXT_PRIMARY, true, ui.back_to_settings_btn);

    max_scroll
}

/// 根据社交链接域名精准匹配 10 大常见平台内置高清图标（其余小众网站使用通用链接图标）
fn social_icon_key(url: &str) -> &'static str {
    let lower = url.to_ascii_lowercase();
    if lower.contains("discord.gg") || lower.contains("discord.com") {
        "soc:discord"
    } else if lower.contains("steamcommunity.com") || lower.contains("steampowered.com") {
        "soc:steam"
    } else if lower.contains("spotify.com") {
        "soc:spotify"
    } else if lower.contains("x.com") || lower.contains("twitter.com") {
        "soc:x"
    } else if lower.contains("youtube.com") || lower.contains("youtu.be") {
        "soc:youtube"
    } else if lower.contains("booth.pm") {
        "soc:booth"
    } else if lower.contains("github.com") {
        "soc:github"
    } else if lower.contains("nicovideo.jp") || lower.contains("nico.ms") {
        "soc:niconico"
    } else if lower.contains("bilibili.com") || lower.contains("b23.tv") {
        "soc:bilibili"
    } else if lower.contains("bsky.app") {
        "soc:bluesky"
    } else {
        "soc:link"
    }
}

/// 格式化房间所有者显示名：若原始名称已带当前语言的房间后缀则不重复拼接
fn format_room_owner_label(raw: &str, max_chars: usize, ui: &UiText) -> String {
    let trimmed = raw.trim();
    let suffix = ui.room_owner_suffix;
    if trimmed.ends_with(suffix.trim()) {
        truncate_chars(trimmed, max_chars).into_owned()
    } else {
        let suffix_len = suffix.chars().count();
        format!(
            "{}{}",
            truncate_chars(trimmed, max_chars.saturating_sub(suffix_len)),
            suffix
        )
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> Cow<'_, str> {
    let count = s.chars().count();
    if count <= max_chars {
        Cow::Borrowed(s)
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        Cow::Owned(out)
    }
}
