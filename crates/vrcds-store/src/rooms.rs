//! 好友房间聚合器（对应 02「在玩 · 好友世界列表」）
//!
//! 按好友的 `location` 去重聚合：
//! - 处于同一可见世界实例的好友归入同一张 `RoomGroup` 卡片（只需查询一次 `/instances/{loc}`）
//! - 私人房间归入 `private_friends`
//! - 网页端活跃（`platform == Web`）归入 `web_friends`

use std::collections::HashMap;

use vrcds_protocol::location::{parse_location, InstanceAccessType, ParsedLocation, RegionFlag};
use vrcds_protocol::models::{FriendSummary, Platform};

/// 对在线好友列表按固定业务优先级排序：
/// 1. 非私人房间玩家（在可见 `wrld_...` 房间内）
/// 2. 私人房间玩家（游戏内 `private` / `traveling`）
/// 3. 网页端活跃玩家（`platform == Web`）
/// 4. 其余离线玩家
/// 同优先级内按状态（Join Me > Active > Ask Me > DND）与昵称字典序稳定排序。
pub fn sort_friends_for_display(friends: &mut [FriendSummary]) {
    friends.sort_by_cached_key(|f| {
        let group = if f.platform == Platform::Web {
            2u8
        } else if !f.is_in_game {
            3u8
        } else if f.location.starts_with("wrld_") {
            0u8
        } else {
            1u8
        };
        (group, f.status as u8, f.display_name.to_lowercase())
    });
}

/// 按房间聚合后的可见世界卡片
#[derive(Debug, Clone)]
pub struct RoomGroup {
    /// 完整 location 字符串（用于查 `/instances/{location}`）
    pub location: String,
    pub access: InstanceAccessType,
    pub region: RegionFlag,
    /// 该房间内好友在好友数组中的索引（避免克隆完整结构体）
    pub friend_indices: Vec<u16>,
}

/// 聚合后的「在玩」页面视图数据
#[derive(Debug, Default)]
pub struct FriendLocationView {
    /// 可见世界房间列表（按同房好友数量降序排列）
    pub rooms: Vec<RoomGroup>,
    /// 私人房间好友索引（其他在线玩家 -> Private Worlds）
    pub private_friends: Vec<u16>,
    /// 网页端活跃好友索引（其他在线玩家 -> Active on Web）
    pub web_friends: Vec<u16>,
}

impl FriendLocationView {
    /// 从好友列表构建去重聚合视图
    pub fn build(friends: &[FriendSummary]) -> Self {
        let mut view = Self::default();
        let mut room_map: HashMap<&str, usize> = HashMap::new();

        for (i, friend) in friends.iter().enumerate() {
            let idx = i as u16;
            if friend.platform == Platform::Web {
                view.web_friends.push(idx);
                continue;
            }
            match parse_location(&friend.location) {
                ParsedLocation::World { access, region, .. } => {
                    if let Some(&room_idx) = room_map.get(friend.location.as_str()) {
                        view.rooms[room_idx].friend_indices.push(idx);
                    } else {
                        let room_idx = view.rooms.len();
                        room_map.insert(friend.location.as_str(), room_idx);
                        view.rooms.push(RoomGroup {
                            location: friend.location.clone(),
                            access,
                            region,
                            friend_indices: vec![idx],
                        });
                    }
                }
                ParsedLocation::Private | ParsedLocation::Traveling => {
                    view.private_friends.push(idx);
                }
                ParsedLocation::Offline => {}
            }
        }

        // 同房好友人数多的房间排在最前面
        view.rooms
            .sort_by(|a, b| b.friend_indices.len().cmp(&a.friend_indices.len()));
        view
    }

    /// 获取需要去重请求 `/instances/{loc}` 的唯一房间数量
    pub fn unique_instance_count(&self) -> usize {
        self.rooms.len()
    }
}
