//! VRCDS 后台网络工作线程（Core 1 / 独立线程）
//!
//! 职责：
//! - 隔离所有 `soc:u + mbedTLS` 同步阻塞 HTTPS 请求，确保 Core 0 渲染恒定 60 FPS
//! - 统一处理：扫码登录、账号密码+2FA、在线好友、按房间去重查 `/instances/{loc}`、
//!   个人/好友 `/profile/{id}`、v1+v2 通知、同意/删除通知、修改个人状态与状态语

#![cfg(target_os = "horizon")]

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use vrcds_net_3ds::{
    clear_p2_cancel, close_network_pool, https_download_bytes, is_network_aborted, is_p2_cancelled,
    vrchat_https_request,
};
use vrcds_protocol::auth::{
    build_basic_auth_header, build_device_status_body, parse_basic_login_response,
    parse_device_code_response, parse_device_status_response, BasicLoginOutcome, DevicePollStatus,
    AUTH_USER_PATH, DEVICE_CODE_PATH, DEVICE_STATUS_PATH, TWO_FACTOR_EMAIL_PATH,
    TWO_FACTOR_TOTP_PATH,
};
use vrcds_protocol::models::{
    CurrentUserBrief, FriendFavoritesData, FriendSummary, InstanceSummary, NotificationItem,
    ProfileOverview,
};
use vrcds_protocol::parser::{
    parse_current_user_brief, parse_friend_favorites, parse_friends_list, parse_instance_detail,
    parse_notifications_v1, parse_notifications_v2, parse_profile_overview,
};
use vrcds_protocol::VRCDS_USER_AGENT;
use vrcds_store::rooms::sort_friends_for_display;

use crate::images::{
    cache_total_bytes, decode_png_to_morton4, load_cached_morton4, save_cached_morton4,
};
use crate::i18n::ui_text;

pub const SESSION_DIR: &str = "sdmc:/3ds/vrcds";
pub const SESSION_FILE: &str = "sdmc:/3ds/vrcds/auth.txt";
pub const ACCOUNTS_FILE: &str = "sdmc:/3ds/vrcds/accounts.txt";
pub const LANG_FILE: &str = "sdmc:/3ds/vrcds/lang.txt";

/// 界面本地化语言枚举（简体中文 / 繁體中文 / English / 日本語）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLang {
    ZhCn = 0,
    ZhTw = 1,
    En = 2,
    Ja = 3,
}

impl AppLang {
    pub fn from_code(s: &str) -> Self {
        match s.trim() {
            "zh-TW" => Self::ZhTw,
            "en" => Self::En,
            "ja" => Self::Ja,
            _ => Self::ZhCn,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ja => "ja",
        }
    }
}

pub fn load_app_lang() -> AppLang {
    if let Ok(raw) = fs::read_to_string(LANG_FILE) {
        if !raw.trim().is_empty() {
            return AppLang::from_code(&raw);
        }
    }
    // 首次启动无 lang.txt 时，自动读取 3DS 系统语言（JP=0, ZH=6, TW=11, 其余默认 English）
    match vrcds_ui_c2d::system_language() {
        0 => AppLang::Ja,
        6 => AppLang::ZhCn,
        11 => AppLang::ZhTw,
        _ => AppLang::En,
    }
}

pub fn save_app_lang(lang: AppLang) {
    let _ = fs::create_dir_all(Path::new(SESSION_DIR));
    let _ = fs::write(LANG_FILE, lang.code().as_bytes());
}

/// 本地已保存的 VRChat 账号（支持多账号切换与 00 登录页头像持久化）
#[derive(Debug, Clone)]
pub struct SavedAccount {
    pub display_name: String,
    pub auth_cookie: String,
    pub avatar_url: String,
}

/// 加载全部已保存账号（自动兼容 2 列旧版 `accounts.txt` 与单账号 `auth.txt`）
pub fn load_saved_accounts(lang: AppLang) -> Vec<SavedAccount> {
    let mut accounts = Vec::new();
    if let Ok(raw) = fs::read_to_string(ACCOUNTS_FILE) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split('\t');
            let name = parts.next().unwrap_or("");
            let cookie = parts.next().unwrap_or("");
            let avatar_url = parts.next().unwrap_or("");
            if !cookie.is_empty() {
                accounts.push(SavedAccount {
                    display_name: name.to_string(),
                    auth_cookie: cookie.to_string(),
                    avatar_url: avatar_url.to_string(),
                });
            }
        }
    }
    if accounts.is_empty() {
        if let Some(old_cookie) = load_session() {
            accounts.push(SavedAccount {
                display_name: ui_text(lang).saved_account_default.to_string(),
                auth_cookie: old_cookie,
                avatar_url: String::new(),
            });
            persist_saved_accounts(&accounts);
        }
    }
    accounts
}

pub fn persist_saved_accounts(accounts: &[SavedAccount]) {
    let _ = fs::create_dir_all(Path::new(SESSION_DIR));
    let mut buf = String::new();
    for acc in accounts {
        let clean_name = acc.display_name.replace(['\t', '\n', '\r'], " ");
        let clean_av = acc.avatar_url.replace(['\t', '\n', '\r'], "");
        buf.push_str(&clean_name);
        buf.push('\t');
        buf.push_str(acc.auth_cookie.trim());
        buf.push('\t');
        buf.push_str(&clean_av);
        buf.push('\n');
    }
    let _ = fs::write(ACCOUNTS_FILE, buf.as_bytes());
}

/// 新增或更新本地账号（将最新登录的账号排到第一位，保留/更新头像缩略图 URL）
pub fn upsert_saved_account(
    display_name: &str,
    auth_cookie: &str,
    avatar_url: Option<&str>,
    lang: AppLang,
) -> Vec<SavedAccount> {
    let mut list = load_saved_accounts(lang);
    let old_av = list
        .iter()
        .find(|a| a.auth_cookie == auth_cookie || a.display_name == display_name)
        .map(|a| a.avatar_url.clone())
        .unwrap_or_default();
    list.retain(|a| a.auth_cookie != auth_cookie && a.display_name != display_name);
    let final_av = avatar_url
        .filter(|u| !u.is_empty())
        .map(|u| u.to_string())
        .unwrap_or(old_av);
    list.insert(
        0,
        SavedAccount {
            display_name: if display_name.is_empty() {
                ui_text(lang).vrchat_account_fallback.to_string()
            } else {
                display_name.to_string()
            },
            auth_cookie: auth_cookie.to_string(),
            avatar_url: final_av,
        },
    );
    persist_saved_accounts(&list);
    save_session(auth_cookie);
    list
}

/// 主线程发给后台网络线程的指令（按 P0 互动/详情 > P1 视口世界 > P2 视口图片 严格串行调度）
pub enum NetCmd {
    /// 同步当前界面语言，供后台线程生成本地化错误与 Toast
    SetLang(AppLang),
    StartDeviceLogin,
    /// 退出扫码页面时立即取消后台 5 秒设备码轮询
    CancelDeviceLogin,
    /// 退出登录/切号时彻底清空后台缓存、待处理队列与长连接池，杜绝跨账号状态污染
    ResetSession,
    LoginBasic {
        username: String,
        password: String,
    },
    VerifyTwoFactor {
        cookie: String,
        code: String,
        is_email_otp: bool,
    },
    /// 登录成功后刷新核心列表（在线好友 + 收藏分组 + 个人主页 + 通知）
    RefreshAll(String),
    /// 按需懒加载离线好友列表（自动分页拉取全部 300+ 离线好友）
    FetchOfflineFriends(String),
    /// 后台异步统计 SD 卡图片缓存大小，避免主线程点击「设置」卡顿
    CalcCacheSize,
    /// 按视口覆盖待拉取的房间世界信息队列（FIFO 正序，从上到下严格按眼前可见顺序加载）
    SetViewportInstances {
        cookie: String,
        locations: Vec<String>,
    },
    /// 按视口覆盖待拉取的图片队列（FIFO 正序，先世界封面后头像，切页/滚动瞬间淘汰旧任务）
    SetViewportImages(Vec<NetImageReq>),
    /// 强制刷新单个房间实例信息（P0）
    FetchInstance {
        cookie: String,
        location: String,
        force: bool,
    },
    /// 邀请自己加入指定房间（POST /invite/myself/to/{location}）
    InviteMyself {
        cookie: String,
        location: String,
    },
    /// 按需懒加载某位好友的完整主页资料（P0 最高优先插队）
    FetchFriendProfile {
        cookie: String,
        user_id: String,
    },
    /// 同意好友申请（v1）
    AcceptNotification {
        cookie: String,
        id: String,
    },
    /// 删除/忽略通知（v1 PUT hide / v2 DELETE）
    DeleteNotification {
        cookie: String,
        id: String,
        version: u8,
    },
    /// 修改当前用户状态灯与状态语
    UpdateMyStatus {
        cookie: String,
        user_id: String,
        status: String,
        status_description: String,
    },
    /// 按视口懒加载图片（P2 优先级；若用户滚走则自动淘汰旧视口任务）
    FetchImage(NetImageReq),
}

/// 后台网络线程回传给主线程的事件
pub enum NetEvent {
    QrReady { url: String },
    TwoFactorRequired { cookie: String, is_email_otp: bool },
    LoginApproved { auth_cookie: String },
    FriendsLoaded(Vec<FriendSummary>),
    OfflineFriendsLoaded(Vec<FriendSummary>),
    FavoritesLoaded(FriendFavoritesData),
    CacheSizeReady(u64),
    InstanceLoaded(InstanceSummary),
    MyDataLoaded {
        brief: CurrentUserBrief,
        profile: Option<ProfileOverview>,
    },
    FriendProfileLoaded(ProfileOverview),
    /// 好友简介加载失败时不毒化缓存，允许用户重新进入自动重试
    FriendProfileFailed(String),
    NotificationsLoaded(Vec<NotificationItem>),
    NotificationRemoved(String),
    StatusUpdated {
        status: String,
        description: String,
    },
    ImageReady {
        key: String,
        morton4: Vec<u8>,
    },
    /// 图片下载或解码失败时通知主线程跳过本轮无限重试，防止堵死后续全部正常头像
    ImageFailed(String),
    Toast(String),
    SessionExpired,
    Error(String),
}

fn append_diag_log(line: &str) {
    let _ = fs::create_dir_all(Path::new(SESSION_DIR));
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("sdmc:/3ds/vrcds/err.log")
    {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
}

pub fn save_session(cookie: &str) {
    let _ = fs::create_dir_all(Path::new(SESSION_DIR));
    let _ = fs::write(SESSION_FILE, cookie.as_bytes());
}

pub fn load_session() -> Option<String> {
    let raw = fs::read_to_string(SESSION_FILE).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub struct NetImageReq {
    pub key: String,
    pub url: String,
    pub cookie: String,
    pub circle_mask: bool,
}

pub fn spawn_net_worker() -> (Sender<NetCmd>, Receiver<NetEvent>, thread::JoinHandle<()>, Arc<AtomicBool>) {
    let (cmd_tx, cmd_rx): (Sender<NetCmd>, Receiver<NetCmd>) = mpsc::channel();
    let (evt_tx, evt_rx): (Sender<NetEvent>, Receiver<NetEvent>) = mpsc::channel();
    let worker_done = Arc::new(AtomicBool::new(false));
    let worker_done_bg = Arc::clone(&worker_done);

    // 单线程严格三级优先级调度器（支持 P0 毫秒级抢占打断 P2 后台图片下载）：
    // P0（最高优先）：登录 / 好友简介（去重只保留最新点击） / 邀请自己 / 强制刷新房间 / 通知操作 / 改状态
    // P1（次高优先）：按当前视口懒加载的房间世界信息（上限 10，先到先得）
    // P2（后台优先）：按当前视口懒加载的 64px 缩略图与徽章（上限 16，随时可被 P0 打断让路）
    let handle = thread::Builder::new()
        .stack_size(192 * 1024)
        .spawn(move || {
            struct DoneGuard(Arc<AtomicBool>);
            impl Drop for DoneGuard {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Release);
                }
            }
            let _done_guard = DoneGuard(worker_done_bg);

            let mut active_device_code: Option<String> = None;
            let mut poll_interval = Duration::from_secs(5);
            let mut lang = AppLang::ZhCn;
            let mut instance_cache: HashMap<String, InstanceSummary> = HashMap::new();
            let mut p0_q: VecDeque<NetCmd> = VecDeque::new();
            let mut p1_q: VecDeque<(String, String)> = VecDeque::new();
            let mut p2_q: VecDeque<NetImageReq> = VecDeque::new();

            let enqueue = |cmd: NetCmd,
                           p0: &mut VecDeque<NetCmd>,
                           p1: &mut VecDeque<(String, String)>,
                           p2: &mut VecDeque<NetImageReq>| {
                match cmd {
                    NetCmd::ResetSession => {
                        // 必须按入队时序立刻清空旧视口队列，绝不能推迟到 p0 弹出时把后续新页面（如 00 账号页）刚发的头像请求误杀！
                        p1.clear();
                        p2.clear();
                        p0.push_back(NetCmd::ResetSession);
                    }
                    NetCmd::FetchFriendProfile { cookie, user_id } => {
                        // 用户快速切换多个好友时，丢弃旧的未执行简介请求，只立刻查眼前正在看的这位好友！
                        p0.retain(|c| !matches!(c, NetCmd::FetchFriendProfile { .. }));
                        p0.push_front(NetCmd::FetchFriendProfile { cookie, user_id });
                    }
                    NetCmd::SetViewportInstances { cookie, locations } => {
                        p1.clear();
                        for loc in locations.into_iter().take(10) {
                            p1.push_back((cookie.clone(), loc));
                        }
                    }
                    NetCmd::SetViewportImages(reqs) => {
                        // 直接覆盖为最新视口的严格正序列表（FIFO），彻底消除倒序与随机感
                        p2.clear();
                        for r in reqs.into_iter().take(16) {
                            p2.push_back(r);
                        }
                    }
                    NetCmd::FetchInstance {
                        cookie,
                        location,
                        force: false,
                    } => {
                        if !p1.iter().any(|(_, l)| l == &location) {
                            p1.push_back((cookie, location));
                        }
                    }
                    NetCmd::FetchImage(req) => {
                        if !p2.iter().any(|r| r.key == req.key) {
                            p2.push_back(req);
                        }
                    }
                    other => p0.push_back(other),
                }
            };

            loop {
                if is_network_aborted() {
                    break;
                }
                // 先把通道里积压的新命令一次性全部归类进 P0/P1/P2；若主线程已断开则立刻退出线程
                loop {
                    match cmd_rx.try_recv() {
                        Ok(c) => enqueue(c, &mut p0_q, &mut p1_q, &mut p2_q),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => return,
                    }
                }
                if is_network_aborted() {
                    break;
                }

                // 若三级队列全空，则阻塞等待新命令或轮询扫码
                if p0_q.is_empty() && p1_q.is_empty() && p2_q.is_empty() {
                    let wait_res = if active_device_code.is_some() {
                        match cmd_rx.recv_timeout(poll_interval) {
                            Ok(c) => Some(c),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match cmd_rx.recv() {
                            Ok(c) => Some(c),
                            Err(_) => break,
                        }
                    };
                    if let Some(c) = wait_res {
                        enqueue(c, &mut p0_q, &mut p1_q, &mut p2_q);
                        while let Ok(more) = cmd_rx.try_recv() {
                            enqueue(more, &mut p0_q, &mut p1_q, &mut p2_q);
                        }
                    }
                }

                // 按 P0 -> P1 -> P2 顺序每次只执行 1 个任务，保证任何用户点击都能 ≤ 50ms 抢占插队响应
                let ui = ui_text(lang);
                if let Some(cmd) = p0_q.pop_front() {
                    clear_p2_cancel();
                    match cmd {
                        NetCmd::SetLang(new_lang) => {
                            lang = new_lang;
                            continue;
                        }
                        NetCmd::CancelDeviceLogin => {
                            active_device_code = None;
                            continue;
                        }
                        NetCmd::ResetSession => {
                            active_device_code = None;
                            instance_cache.clear();
                            close_network_pool();
                            continue;
                        }
                        NetCmd::StartDeviceLogin => {
                            active_device_code = None;
                            match vrchat_https_request(
                                "POST",
                                DEVICE_CODE_PATH,
                                VRCDS_USER_AGENT,
                                None,
                                None,
                                Some("{}"),
                                8192,
                            ) {
                                Ok(resp) => match parse_device_code_response(resp.status, &resp.body) {
                                    Ok(sess) => {
                                        poll_interval = Duration::from_secs(sess.interval_secs as u64);
                                        active_device_code = Some(sess.device_code.to_string());
                                        let _ = evt_tx.send(NetEvent::QrReady {
                                            url: sess.verification_url,
                                        });
                                    }
                                    Err(e) => {
                                        let _ = evt_tx.send(NetEvent::Error(format!(
                                            "{}{}",
                                            ui.net_err_device_code_prefix, e
                                        )));
                                    }
                                },
                                Err(rc) => {
                                    let _ = evt_tx.send(NetEvent::Error(format!(
                                        "{}{})",
                                        ui.net_err_network_prefix, rc
                                    )));
                                }
                            }
                            continue;
                        }
                        NetCmd::LoginBasic { username, password } => {
                            active_device_code = None;
                            let auth_hdr = build_basic_auth_header(&username, &password);
                            match vrchat_https_request(
                                "GET",
                                AUTH_USER_PATH,
                                VRCDS_USER_AGENT,
                                None,
                                Some(&auth_hdr),
                                None,
                                128 * 1024,
                            ) {
                                Ok(resp) => match parse_basic_login_response(resp.status, &resp.body) {
                                    BasicLoginOutcome::Authenticated => {
                                        if let Some(cookie) = resp.auth_cookie {
                                            save_session(&cookie);
                                            let _ = evt_tx.send(NetEvent::LoginApproved {
                                                auth_cookie: cookie,
                                            });
                                        } else {
                                            let _ = evt_tx.send(NetEvent::Error(
                                                ui.net_err_login_no_cookie.into(),
                                            ));
                                        }
                                    }
                                    BasicLoginOutcome::RequiresTwoFactor { is_email_otp } => {
                                        if let Some(cookie) = resp.auth_cookie {
                                            let _ = evt_tx.send(NetEvent::TwoFactorRequired {
                                                cookie,
                                                is_email_otp,
                                            });
                                        } else {
                                            let _ = evt_tx.send(NetEvent::Error(
                                                ui.net_err_2fa_no_cookie.into(),
                                            ));
                                        }
                                    }
                                    BasicLoginOutcome::Failed(msg) => {
                                        let _ = evt_tx.send(NetEvent::Error(msg.to_string()));
                                    }
                                },
                                Err(rc) => {
                                    let _ = evt_tx.send(NetEvent::Error(format!(
                                        "{}{})",
                                        ui.net_err_login_network_prefix, rc
                                    )));
                                }
                            }
                            continue;
                        }
                        NetCmd::VerifyTwoFactor {
                            cookie,
                            code,
                            is_email_otp,
                        } => {
                            let path = if is_email_otp {
                                TWO_FACTOR_EMAIL_PATH
                            } else {
                                TWO_FACTOR_TOTP_PATH
                            };
                            let body = format!(r#"{{"code":"{}"}}"#, code.trim());
                            match vrchat_https_request(
                                "POST",
                                path,
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                Some(&body),
                                8192,
                            ) {
                                Ok(resp) if resp.status == 200 => {
                                    let final_cookie = resp.auth_cookie.unwrap_or(cookie);
                                    save_session(&final_cookie);
                                    let _ = evt_tx.send(NetEvent::LoginApproved {
                                        auth_cookie: final_cookie,
                                    });
                                }
                                Ok(resp) => {
                                    let _ = evt_tx.send(NetEvent::Error(format!(
                                        "{}{}",
                                        ui.net_err_2fa_http_prefix, resp.status
                                    )));
                                }
                                Err(rc) => {
                                    let _ = evt_tx.send(NetEvent::Error(format!(
                                        "{}{})",
                                        ui.net_err_2fa_network_prefix, rc
                                    )));
                                }
                            }
                            continue;
                        }
                        NetCmd::RefreshAll(cookie) => {
                            active_device_code = None;
                            instance_cache.clear();
                            // 1) 自动分页拉取全部在线好友并按“非私人房 -> 私人房 -> 网页端”排序
                            let mut all_online: Vec<FriendSummary> = Vec::new();
                            let mut online_err: Option<NetEvent> = None;
                            for page in 0..10usize {
                                if is_network_aborted() {
                                    break;
                                }
                                let offset = page * 100;
                                match vrchat_https_request(
                                    "GET",
                                    &format!("/auth/user/friends?offline=false&n=100&offset={offset}"),
                                    VRCDS_USER_AGENT,
                                    Some(&cookie),
                                    None,
                                    None,
                                    160 * 1024,
                                ) {
                                    Ok(resp) if resp.status == 200 => match parse_friends_list(&resp.body) {
                                        Ok(batch) => {
                                            let got = batch.len();
                                            all_online.extend(batch);
                                            if got < 100 {
                                                break;
                                            }
                                        }
                                        Err(_) => {
                                            if page == 0 {
                                                online_err = Some(NetEvent::Error(
                                                    ui.net_err_parse_friends.into(),
                                                ));
                                            }
                                            break;
                                        }
                                    },
                                    Ok(resp) if resp.status == 401 => {
                                        online_err = Some(NetEvent::SessionExpired);
                                        break;
                                    }
                                    Ok(resp) => {
                                        if page == 0 {
                                            online_err = Some(NetEvent::Error(format!(
                                                "{}{}",
                                                ui.net_err_friends_http_prefix, resp.status
                                            )));
                                        }
                                        break;
                                    }
                                    Err(rc) => {
                                        if page == 0 {
                                            online_err = Some(NetEvent::Error(format!(
                                                "{}{})",
                                                ui.net_err_friends_network_prefix, rc
                                            )));
                                        }
                                        break;
                                    }
                                }
                            }
                            if let Some(err_evt) = online_err {
                                let is_expired = matches!(err_evt, NetEvent::SessionExpired);
                                let _ = evt_tx.send(err_evt);
                                if is_expired {
                                    continue;
                                }
                            } else {
                                sort_friends_for_display(&mut all_online);
                                let _ = evt_tx.send(NetEvent::FriendsLoaded(all_online));
                            }

                            // 2) 拉取当前用户信息 + /profile/{myId}?asSelf=true（64KB 缓冲防止长简介截断）
                            if let Ok(resp) = vrchat_https_request(
                                "GET",
                                AUTH_USER_PATH,
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                96 * 1024,
                            ) {
                                if resp.status == 200 {
                                    if let Ok(brief) = parse_current_user_brief(&resp.body) {
                                        let prof_path = format!("/profile/{}?asSelf=true", brief.id);
                                        let profile = vrchat_https_request(
                                            "GET",
                                            &prof_path,
                                            VRCDS_USER_AGENT,
                                            Some(&cookie),
                                            None,
                                            None,
                                            64 * 1024,
                                        )
                                        .ok()
                                        .filter(|r| r.status == 200)
                                        .and_then(|r| parse_profile_overview(&r.body).ok());

                                        if brief.is_in_game && brief.location.starts_with("wrld_") {
                                            if let Ok(ir) = vrchat_https_request(
                                                "GET",
                                                &format!("/instances/{}", brief.location),
                                                VRCDS_USER_AGENT,
                                                Some(&cookie),
                                                None,
                                                None,
                                                96 * 1024,
                                            ) {
                                                if ir.status == 200 {
                                                    if let Ok(inst) = parse_instance_detail(&ir.body) {
                                                        instance_cache.insert(inst.location.clone(), inst.clone());
                                                        let _ = evt_tx.send(NetEvent::InstanceLoaded(inst));
                                                    }
                                                }
                                            }
                                        }

                                        let _ = evt_tx.send(NetEvent::MyDataLoaded { brief, profile });
                                    }
                                }
                            }

                            // 3) 合并拉取 v1 + v2 通知
                            let mut all_notifs = Vec::new();
                            if let Ok(r1) = vrchat_https_request(
                                "GET",
                                "/auth/user/notifications?n=20",
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                32 * 1024,
                            ) {
                                if r1.status == 200 {
                                    if let Ok(mut v1) = parse_notifications_v1(&r1.body) {
                                        all_notifs.append(&mut v1);
                                    }
                                }
                            }
                            if let Ok(r2) = vrchat_https_request(
                                "GET",
                                "/notifications?n=20",
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                32 * 1024,
                            ) {
                                if r2.status == 200 {
                                    if let Ok(mut v2) = parse_notifications_v2(&r2.body) {
                                        all_notifs.append(&mut v2);
                                    }
                                }
                            }
                            let _ = evt_tx.send(NetEvent::NotificationsLoaded(all_notifs));

                            // 4) 拉取好友收藏夹自定义分组名与分页收藏列表（最多 3 组 × 100 = 300 人）
                            let fav_groups_json = vrchat_https_request(
                                "GET",
                                "/favorite/groups?type=friend",
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                16 * 1024,
                            )
                            .ok()
                            .filter(|r| r.status == 200)
                            .map(|r| r.body)
                            .unwrap_or_default();
                            let mut fav_data = parse_friend_favorites(&fav_groups_json, "[]");
                            for page in 0..4usize {
                                if is_network_aborted() {
                                    break;
                                }
                                let offset = page * 100;
                                let Some(resp) = vrchat_https_request(
                                    "GET",
                                    &format!("/favorites?type=friend&n=100&offset={offset}"),
                                    VRCDS_USER_AGENT,
                                    Some(&cookie),
                                    None,
                                    None,
                                    64 * 1024,
                                )
                                .ok()
                                .filter(|r| r.status == 200) else {
                                    break;
                                };
                                let batch = parse_friend_favorites("[]", &resp.body);
                                let mut added = 0usize;
                                for gi in 0..3 {
                                    for uid in batch.group_user_ids[gi].iter() {
                                        if !fav_data.group_user_ids[gi].contains(uid) {
                                            fav_data.group_user_ids[gi].push(uid.clone());
                                            added += 1;
                                        }
                                    }
                                }
                                if added < 100 {
                                    break;
                                }
                            }
                            let _ = evt_tx.send(NetEvent::FavoritesLoaded(fav_data));
                            continue;
                        }
                        NetCmd::FetchOfflineFriends(cookie) => {
                            // 自动分页拉取全部离线好友（每页 100 人，上限 10 页 = 1000 人），每拉完一页立刻增量推送！
                            let mut all_offline: Vec<FriendSummary> = Vec::new();
                            for page in 0..10usize {
                                if is_network_aborted() {
                                    break;
                                }
                                let offset = page * 100;
                                let Ok(resp) = vrchat_https_request(
                                    "GET",
                                    &format!("/auth/user/friends?offline=true&n=100&offset={offset}"),
                                    VRCDS_USER_AGENT,
                                    Some(&cookie),
                                    None,
                                    None,
                                    160 * 1024,
                                ) else {
                                    break;
                                };
                                if resp.status != 200 {
                                    break;
                                }
                                let Ok(batch) = parse_friends_list(&resp.body) else {
                                    break;
                                };
                                let got = batch.len();
                                all_offline.extend(batch);
                                let _ = evt_tx.send(NetEvent::OfflineFriendsLoaded(all_offline.clone()));
                                if got < 100 {
                                    break;
                                }
                            }
                            continue;
                        }
                        NetCmd::CalcCacheSize => {
                            let bytes = cache_total_bytes();
                            let _ = evt_tx.send(NetEvent::CacheSizeReady(bytes));
                            continue;
                        }
                        NetCmd::FetchInstance {
                            cookie,
                            location,
                            force: _,
                        } => {
                            if let Ok(ir) = vrchat_https_request(
                                "GET",
                                &format!("/instances/{location}"),
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                96 * 1024,
                            ) {
                                if ir.status == 200 {
                                    if let Ok(inst) = parse_instance_detail(&ir.body) {
                                        instance_cache.insert(inst.location.clone(), inst.clone());
                                        let _ = evt_tx.send(NetEvent::InstanceLoaded(inst));
                                        let _ = evt_tx
                                            .send(NetEvent::Toast(ui.net_toast_room_refreshed.into()));
                                    }
                                }
                            }
                            continue;
                        }
                        NetCmd::InviteMyself { cookie, location } => {
                            let path = format!("/invite/myself/to/{location}");
                            match vrchat_https_request(
                                "POST",
                                &path,
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                Some("{}"),
                                8192,
                            ) {
                                Ok(r) if r.status == 200 => {
                                    let _ = evt_tx
                                        .send(NetEvent::Toast(ui.net_toast_invite_sent.into()));
                                }
                                Ok(r) => {
                                    let _ = evt_tx.send(NetEvent::Toast(format!(
                                        "{}{}",
                                        ui.net_toast_invite_failed_prefix, r.status
                                    )));
                                }
                                Err(rc) => {
                                    let _ = evt_tx.send(NetEvent::Toast(format!(
                                        "{}{})",
                                        ui.net_toast_invite_network_prefix, rc
                                    )));
                                }
                            }
                            continue;
                        }
                        NetCmd::FetchFriendProfile { cookie, user_id } => {
                            // VRChat 官方唯一包含好友 bio/bioLinks/badges/languages 的接口是 GET /profile/{userId}
                            // （切勿传 withGroupsAndWorlds=true 防止爆缓冲，也切勿用已移除 bio 的 /users/{id} 覆盖！）
                            let mut loaded: Option<ProfileOverview> = None;
                            match vrchat_https_request(
                                "GET",
                                &format!("/profile/{user_id}"),
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                96 * 1024,
                            ) {
                                Ok(r) if r.status == 200 => match parse_profile_overview(&r.body) {
                                    Ok(mut prof) => {
                                        if prof.id.is_empty() {
                                            prof.id = user_id.clone().into();
                                        }
                                        loaded = Some(prof);
                                    }
                                    Err(e) => {
                                        append_diag_log(&format!(
                                            "[PROF] parse_err uid={user_id} len={} err={e}",
                                            r.body.len()
                                        ));
                                    }
                                },
                                Ok(r) => {
                                    append_diag_log(&format!(
                                        "[PROF] http={} uid={user_id} len={}",
                                        r.status,
                                        r.body.len()
                                    ));
                                }
                                Err(rc) => {
                                    append_diag_log(&format!("[PROF] net_err={rc} uid={user_id}"));
                                }
                            }
                            if let Some(prof) = loaded {
                                let _ = evt_tx.send(NetEvent::FriendProfileLoaded(prof));
                            } else {
                                // 绝不塞入假空简介毒化 friend_profiles，下次点击该好友可立刻重试
                                let _ = evt_tx.send(NetEvent::FriendProfileFailed(user_id));
                            }
                            continue;
                        }
                        NetCmd::AcceptNotification { cookie, id } => {
                            let path = format!("/auth/user/notifications/{id}/accept");
                            if let Ok(r) = vrchat_https_request(
                                "PUT",
                                &path,
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                4096,
                            ) {
                                if r.status == 200 {
                                    let _ = evt_tx.send(NetEvent::NotificationRemoved(id));
                                }
                            }
                            continue;
                        }
                        NetCmd::DeleteNotification {
                            cookie,
                            id,
                            version,
                        } => {
                            let (method, path) = if version >= 2 {
                                ("DELETE", format!("/notifications/{id}"))
                            } else {
                                ("PUT", format!("/auth/user/notifications/{id}/hide"))
                            };
                            if let Ok(r) = vrchat_https_request(
                                method,
                                &path,
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                None,
                                4096,
                            ) {
                                if r.status == 200 {
                                    let _ = evt_tx.send(NetEvent::NotificationRemoved(id));
                                }
                            }
                            continue;
                        }
                        NetCmd::UpdateMyStatus {
                            cookie,
                            user_id,
                            status,
                            status_description,
                        } => {
                            let path = format!("/users/{user_id}");
                            let body = serde_json::json!({
                                "status": status,
                                "statusDescription": status_description
                            })
                            .to_string();
                            if let Ok(r) = vrchat_https_request(
                                "PUT",
                                &path,
                                VRCDS_USER_AGENT,
                                Some(&cookie),
                                None,
                                Some(&body),
                                16 * 1024,
                            ) {
                                if r.status == 200 {
                                    let _ = evt_tx.send(NetEvent::StatusUpdated {
                                        status,
                                        description: status_description,
                                    });
                                }
                            }
                            continue;
                        }
                        NetCmd::SetViewportInstances { .. }
                        | NetCmd::SetViewportImages(_)
                        | NetCmd::FetchImage(_) => {}
                    }
                    continue;
                }

                // P1：按视口懒加载单个房间世界信息（96KB 缓冲防 unityPackages 截断）
                if let Some((cookie, location)) = p1_q.pop_front() {
                    if let Some(cached) = instance_cache.get(&location) {
                        let _ = evt_tx.send(NetEvent::InstanceLoaded(cached.clone()));
                        continue;
                    }
                    if let Ok(ir) = vrchat_https_request(
                        "GET",
                        &format!("/instances/{location}"),
                        VRCDS_USER_AGENT,
                        Some(&cookie),
                        None,
                        None,
                        96 * 1024,
                    ) {
                        if ir.status == 200 {
                            if let Ok(inst) = parse_instance_detail(&ir.body) {
                                instance_cache.insert(inst.location.clone(), inst.clone());
                                let _ = evt_tx.send(NetEvent::InstanceLoaded(inst));
                            }
                        }
                    }
                    continue;
                }

                // P2：按视口懒加载单张图片（SD 卡直读 8KB Morton4 零解码，可被 P0 瞬间抢占打断让路）
                if let Some(req) = p2_q.pop_front() {
                    if is_network_aborted() {
                        break;
                    }
                    if let Some(cached) = load_cached_morton4(&req.url, req.circle_mask) {
                        let _ = evt_tx.send(NetEvent::ImageReady {
                            key: req.key,
                            morton4: cached,
                        });
                        continue;
                    }
                    // 若刚刚已有 P0 指令到达，立刻把图片放回队首并先去处理 P0
                    if is_p2_cancelled() {
                        p2_q.push_front(req);
                        continue;
                    }
                    let mut preempted = false;
                    let ok = match https_download_bytes(
                        &req.url,
                        VRCDS_USER_AGENT,
                        Some(&req.cookie),
                        256 * 1024,
                    ) {
                        Ok(bytes) => {
                            if is_network_aborted() {
                                break;
                            }
                            if is_p2_cancelled() {
                                preempted = true;
                                false
                            } else if let Some(morton4) = decode_png_to_morton4(&bytes, req.circle_mask) {
                                save_cached_morton4(&req.url, req.circle_mask, &morton4);
                                let _ = evt_tx.send(NetEvent::ImageReady {
                                    key: req.key.clone(),
                                    morton4,
                                });
                                true
                            } else {
                                append_diag_log(&format!(
                                    "[IMG] decode_fail key={} len={}",
                                    req.key,
                                    bytes.len()
                                ));
                                false
                            }
                        }
                        Err(-99) => {
                            preempted = true;
                            false
                        }
                        Err(rc) => {
                            if !is_network_aborted() {
                                append_diag_log(&format!("[IMG] net_err={rc} key={}", req.key));
                            }
                            false
                        }
                    };
                    if preempted {
                        if !is_network_aborted() {
                            // 仅让路给 P0，不标失败、不写日志，P0 跑完后自动继续下载
                            p2_q.push_front(req);
                        }
                    } else if !ok {
                        let _ = evt_tx.send(NetEvent::ImageFailed(req.key));
                    }
                    continue;
                }

                // 定时轮询扫码授权状态
                if let Some(ref code) = active_device_code.clone() {
                    let body = build_device_status_body(code);
                    if let Ok(resp) = vrchat_https_request(
                        "POST",
                        DEVICE_STATUS_PATH,
                        VRCDS_USER_AGENT,
                        None,
                        None,
                        Some(&body),
                        128 * 1024,
                    ) {
                        if resp.status == 200 {
                            if let Some(cookie) = resp.auth_cookie {
                                active_device_code = None;
                                save_session(&cookie);
                                let _ = evt_tx.send(NetEvent::LoginApproved { auth_cookie: cookie });
                                continue;
                            }
                        }
                        match parse_device_status_response(resp.status, &resp.body) {
                            DevicePollStatus::Approved { .. } => {
                                active_device_code = None;
                                if let Some(cookie) = resp.auth_cookie {
                                    save_session(&cookie);
                                    let _ = evt_tx.send(NetEvent::LoginApproved { auth_cookie: cookie });
                                }
                            }
                            DevicePollStatus::SlowDown => {
                                poll_interval = (poll_interval + Duration::from_secs(5)).min(Duration::from_secs(30));
                            }
                            DevicePollStatus::Expired | DevicePollStatus::Denied => {
                                active_device_code = None;
                                let _ = evt_tx.send(NetEvent::Error(ui.net_err_qr_expired.into()));
                            }
                            DevicePollStatus::Pending => {}
                            DevicePollStatus::Failed(msg) => {
                                active_device_code = None;
                                let _ = evt_tx.send(NetEvent::Error(msg.to_string()));
                            }
                        }
                    }
                }
            }
        })
        .expect("启动网络工作线程失败");

    (cmd_tx, evt_rx, handle, worker_done)
}
