//! 跨平台多账号持久化存储（支持 00 账号选择页头像 URL 持久化与旧版兼容迁移）

use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedAccount {
    pub display_name: String,
    pub auth_cookie: String,
    pub avatar_url: String,
}

pub fn load_accounts_from_dir(dir: &Path) -> Vec<SavedAccount> {
    let accounts_file = dir.join("accounts.txt");
    let legacy_file = dir.join("auth.txt");
    let mut accounts = Vec::new();

    if let Ok(raw) = fs::read_to_string(&accounts_file) {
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
        if let Ok(raw) = fs::read_to_string(&legacy_file) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                accounts.push(SavedAccount {
                    display_name: "已保存账号".to_string(),
                    auth_cookie: trimmed.to_string(),
                    avatar_url: String::new(),
                });
                persist_accounts_to_dir(dir, &accounts);
            }
        }
    }
    accounts
}

pub fn persist_accounts_to_dir(dir: &Path, accounts: &[SavedAccount]) {
    let _ = fs::create_dir_all(dir);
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
    let _ = fs::write(dir.join("accounts.txt"), buf.as_bytes());
}

pub fn upsert_account_in_dir(
    dir: &Path,
    display_name: &str,
    auth_cookie: &str,
    avatar_url: Option<&str>,
) -> Vec<SavedAccount> {
    let mut list = load_accounts_from_dir(dir);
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
                "VRChat 账号".to_string()
            } else {
                display_name.to_string()
            },
            auth_cookie: auth_cookie.to_string(),
            avatar_url: final_av,
        },
    );
    persist_accounts_to_dir(dir, &list);
    let _ = fs::write(dir.join("auth.txt"), auth_cookie.as_bytes());
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_roundtrip_preserves_avatar_url_after_logout() {
        let tmp = std::env::temp_dir().join("vrcds_test_accounts_roundtrip");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let av = "https://api.vrchat.cloud/api/1/image/file_abc/1/64";
        let list = upsert_account_in_dir(&tmp, "mdogwoop", "authcookie_123", Some(av));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].avatar_url, av);

        // 模拟无头像更新（如仅更新 cookie）时不丢失原有头像 URL
        let list2 = upsert_account_in_dir(&tmp, "mdogwoop", "authcookie_123", None);
        assert_eq!(list2[0].avatar_url, av);

        // 模拟退出登录后重新加载 accounts.txt
        let reloaded = load_accounts_from_dir(&tmp);
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded[0].display_name, "mdogwoop");
        assert_eq!(reloaded[0].avatar_url, av);

        let _ = fs::remove_dir_all(&tmp);
    }
}
