//! 跨平台 64 槽位真 LRU 纹理池与失败跳过管理器（3DS 与 PC 测试共用同一份实现）

use std::collections::{HashMap, HashSet};

pub const MAX_TEX_SLOTS: usize = 64;

#[derive(Debug, Clone)]
pub struct LruTexPool {
    tex_map: HashMap<String, u32>,
    failed_imgs: HashSet<String>,
    slot_owner: Vec<Option<String>>,
    slot_lru: Vec<u64>,
    lru_tick: u64,
}

impl Default for LruTexPool {
    fn default() -> Self {
        Self::new(MAX_TEX_SLOTS)
    }
}

impl LruTexPool {
    pub fn new(capacity: usize) -> Self {
        Self {
            tex_map: HashMap::new(),
            failed_imgs: HashSet::new(),
            slot_owner: vec![None; capacity],
            slot_lru: vec![0; capacity],
            lru_tick: 1,
        }
    }

    pub fn map(&self) -> &HashMap<String, u32> {
        &self.tex_map
    }

    pub fn get_slot(&self, key: &str) -> Option<u32> {
        self.tex_map.get(key).copied()
    }

    pub fn contains(&self, key: &str) -> bool {
        self.tex_map.contains_key(key)
    }

    pub fn is_failed(&self, key: &str) -> bool {
        self.failed_imgs.contains(key)
    }

    pub fn should_request(&self, key: &str) -> bool {
        !self.tex_map.contains_key(key) && !self.failed_imgs.contains(key)
    }

    pub fn mark_failed(&mut self, key: String) {
        self.failed_imgs.insert(key);
    }

    pub fn clear_failed(&mut self) {
        self.failed_imgs.clear();
    }

    /// 退出登录/切号时彻底清空全部显存映射（防止跨账号串图）
    pub fn clear_all(&mut self) {
        self.tex_map.clear();
        self.failed_imgs.clear();
        for o in &mut self.slot_owner {
            *o = None;
        }
        for t in &mut self.slot_lru {
            *t = 0;
        }
    }

    /// 为指定 key 分配槽位（若已满则按 LRU 淘汰最久未使用的非核心常驻槽位）
    pub fn allocate_slot(&mut self, key: &str) -> usize {
        if let Some(&existing) = self.tex_map.get(key) {
            return existing as usize;
        }
        if let Some(free_idx) = self.slot_owner.iter().position(|o| o.is_none()) {
            return free_idx;
        }
        let mut victim = 0usize;
        let mut best_score = u64::MAX;
        for i in 0..self.slot_owner.len() {
            let is_pinned = self.slot_owner[i]
                .as_deref()
                .map(|k| k == "me:avatar" || k.starts_with("bdg:") || k.starts_with("acc:"))
                .unwrap_or(false);
            let score = if is_pinned {
                self.slot_lru[i].saturating_add(1 << 40)
            } else {
                self.slot_lru[i]
            };
            if score < best_score {
                best_score = score;
                victim = i;
            }
        }
        victim
    }

    /// 仅在底层 GPU 上传成功后提交映射，覆写前先删除旧 key 彻底杜绝“张冠李戴”
    pub fn commit_upload(&mut self, slot: usize, key: String) {
        self.lru_tick = self.lru_tick.wrapping_add(1);
        if let Some(old_key) = self.slot_owner[slot].take() {
            if old_key != key {
                self.tex_map.remove(&old_key);
            }
        }
        self.slot_owner[slot] = Some(key.clone());
        self.slot_lru[slot] = self.lru_tick;
        self.failed_imgs.remove(&key);
        self.tex_map.insert(key, slot as u32);
    }

    /// 标记当前视口内正在使用的 key 为活跃（防止常看项被误淘汰）
    pub fn touch(&mut self, key: &str) {
        if let Some(&slot) = self.tex_map.get(key) {
            self.lru_tick = self.lru_tick.wrapping_add(1);
            self.slot_lru[slot as usize] = self.lru_tick;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_eviction_removes_old_key_and_pins_core_avatars() {
        let mut pool = LruTexPool::new(4);
        let s0 = pool.allocate_slot("me:avatar");
        pool.commit_upload(s0, "me:avatar".into());
        let s1 = pool.allocate_slot("usr:1");
        pool.commit_upload(s1, "usr:1".into());
        let s2 = pool.allocate_slot("usr:2");
        pool.commit_upload(s2, "usr:2".into());
        let s3 = pool.allocate_slot("usr:3");
        pool.commit_upload(s3, "usr:3".into());

        // 访问一次 usr:1，使 usr:2 成为最久未使用的非核心项
        pool.touch("usr:1");

        let s_new = pool.allocate_slot("usr:4");
        assert_eq!(s_new, s2, "应淘汰最久未使用的 usr:2，而非被钉住的 me:avatar 或刚访问的 usr:1");
        pool.commit_upload(s_new, "usr:4".into());

        assert!(pool.contains("me:avatar"));
        assert!(pool.contains("usr:1"));
        assert!(!pool.contains("usr:2"), "旧 key 必须被彻底移除，防止张冠李戴");
        assert!(pool.contains("usr:4"));
        assert_eq!(pool.get_slot("usr:4"), Some(s2 as u32));
    }

    #[test]
    fn failed_image_is_skipped_until_cleared() {
        let mut pool = LruTexPool::new(4);
        assert!(pool.should_request("usr:bad"));
        pool.mark_failed("usr:bad".into());
        assert!(!pool.should_request("usr:bad"));
        pool.clear_failed();
        assert!(pool.should_request("usr:bad"));
    }
}
