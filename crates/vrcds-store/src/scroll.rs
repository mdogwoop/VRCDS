//! Nintendo 3DS 物理双屏 320px 居中贯通滚动数学模型
//!
//! 硬件几何与交互约束（对齐任天堂 3DS 原生通知列表）：
//! - 上屏分辨率：400 × 240 px（不可触摸，顶部状态栏占 22px，可用列表视口高 218px）
//! - 下屏分辨率：320 × 240 px（电阻触摸屏，底部导航栏占 32px，可用列表视口高 208px）
//! - 物理中心对齐：上屏左右各比下屏宽出 `(400 - 320) / 2 = 40 px`，上屏卡片严格 320px 居中
//! - **核心触控原则**：`scroll_y == 0` 时，第 1 个列表项默认位于**下屏顶部**（确保直接可点！）；
//!   手指在下屏向上滑（`scroll_y` 增大）时，下屏元素才穿过铰链（`HINGE_GAP_PX`）自然顶入上屏！

/// 上屏物理宽度（像素）
pub const TOP_SCREEN_WIDTH: i32 = 400;
/// 下屏物理宽度（像素）
pub const BOTTOM_SCREEN_WIDTH: i32 = 320;
/// 物理屏幕高度（像素）
pub const SCREEN_HEIGHT: i32 = 240;

/// 上屏居中对齐下屏时的水平偏移量（40px）
pub const TOP_ALIGN_OFFSET_X: i32 = (TOP_SCREEN_WIDTH - BOTTOM_SCREEN_WIDTH) / 2;

/// 上屏顶部状态栏高度
pub const TOP_STATUS_BAR_H: i32 = 22;
/// 下屏底部导航栏高度
pub const BOTTOM_NAV_BAR_H: i32 = 32;

/// 3DS 铰链物理间距补偿（像素）
pub const HINGE_GAP_PX: i32 = 24;

/// 上屏列表可视高度
pub const TOP_LIST_VIEWPORT_H: i32 = SCREEN_HEIGHT - TOP_STATUS_BAR_H;
/// 下屏列表可视高度
pub const BOTTOM_LIST_VIEWPORT_H: i32 = SCREEN_HEIGHT - BOTTOM_NAV_BAR_H;

/// 双屏贯通滚动状态机
#[derive(Debug, Clone, Copy)]
pub struct DualScreenScroll {
    /// 全局逻辑滚动偏移量（`0` 表示第 1 项位于下屏顶部）
    pub scroll_y: i32,
    /// 列表总内容高度
    pub content_height: i32,
}

/// 单个列表项在屏幕上的绘制坐标
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl DualScreenScroll {
    pub fn new(content_height: i32) -> Self {
        Self {
            scroll_y: 0,
            content_height: content_height.max(0),
        }
    }

    /// 滚动指定增量（正值表示手指向上滑，把下屏元素顶入上屏）
    pub fn scroll_by(&mut self, delta_y: i32) {
        let max_scroll = (self.content_height - BOTTOM_LIST_VIEWPORT_H).max(0);
        self.scroll_y = (self.scroll_y + delta_y).clamp(0, max_scroll);
    }

    /// 计算逻辑项 `[item_y, item_y + item_h]` 在【下屏】的绘制区域
    /// `scroll_y == 0` 时，`item_y == 0` 恰好位于下屏顶端 `y = 0`（立即可触摸点击！）
    pub fn project_to_bottom_screen(&self, item_y: i32, item_h: i32, pad_x: i32) -> Option<DrawRect> {
        let screen_y = item_y - self.scroll_y;
        if screen_y + item_h <= 0 || screen_y >= BOTTOM_LIST_VIEWPORT_H {
            return None;
        }
        Some(DrawRect {
            x: pad_x,
            y: screen_y,
            width: BOTTOM_SCREEN_WIDTH - pad_x * 2,
            height: item_h,
        })
    }

    /// 计算逻辑项 `[item_y, item_y + item_h]` 在【上屏】的绘制区域
    /// 仅当元素被向上滑出下屏顶端并越过铰链间距 `HINGE_GAP_PX` 后，才自然顶入上屏底端！
    pub fn project_to_top_screen(&self, item_y: i32, item_h: i32, pad_x: i32) -> Option<DrawRect> {
        // 下屏 y = 0 对应上屏底端下方 HINGE_GAP_PX 处，因此上屏 y = SCREEN_HEIGHT + HINGE_GAP_PX + (item_y - scroll_y)
        let screen_y = SCREEN_HEIGHT + HINGE_GAP_PX + (item_y - self.scroll_y);
        if screen_y + item_h <= TOP_STATUS_BAR_H || screen_y >= SCREEN_HEIGHT {
            return None;
        }
        Some(DrawRect {
            x: TOP_ALIGN_OFFSET_X + pad_x,
            y: screen_y,
            width: BOTTOM_SCREEN_WIDTH - pad_x * 2,
            height: item_h,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::FriendLocationView;
    use compact_str::CompactString;
    use vrcds_protocol::models::{FriendSummary, Platform, TrustRank, UserStatus};

    #[test]
    fn first_item_starts_on_bottom_screen_and_slides_into_top_screen() {
        let mut sc = DualScreenScroll::new(900);

        // 初始状态 (scroll_y = 0)：第 1 项位于下屏顶部，上屏不显示
        let bot0 = sc.project_to_bottom_screen(8, 38, 8).unwrap();
        assert_eq!(bot0.x, 8);
        assert_eq!(bot0.y, 8);
        assert_eq!(bot0.width, 304);
        assert!(sc.project_to_top_screen(8, 38, 8).is_none());

        // 手指向上滑 120px 后，第 1 项越过铰链自然顶入上屏且保持 304px 居中对齐！
        sc.scroll_by(120);
        let top0 = sc.project_to_top_screen(8, 38, 8).unwrap();
        assert_eq!(top0.x, 48); // 40px 居中偏移 + 8px 内边距
        assert_eq!(top0.width, 304);
        assert_eq!(top0.y, SCREEN_HEIGHT + HINGE_GAP_PX + (8 - 120));
    }

    #[test]
    fn room_aggregator_deduplicates_friends_in_same_world() {
        let mk = |id: &str, loc: &str, plat: Platform| FriendSummary {
            id: CompactString::from(id),
            display_name: CompactString::from(id),
            status: UserStatus::Active,
            status_description: CompactString::default(),
            location: loc.to_string(),
            platform: plat,
            rank: TrustRank::User,
            avatar_raw_url: String::new(),
            is_in_game: plat != Platform::Web && loc != "offline",
        };
        let friends = vec![
            mk("u1", "wrld_1:100~hidden(u1)~region(jp)", Platform::Windows),
            mk("u2", "wrld_1:100~hidden(u1)~region(jp)", Platform::Windows),
            mk("u3", "private", Platform::Android),
            mk("u4", "offline", Platform::Web),
        ];
        let view = FriendLocationView::build(&friends);
        assert_eq!(view.unique_instance_count(), 1);
        assert_eq!(view.rooms[0].friend_indices, vec![0, 1]);
        assert_eq!(view.private_friends, vec![2]);
        assert_eq!(view.web_friends, vec![3]);
    }
}
