//! VRCDS 3DS 原生 HTTPS 客户端安全封装

/// HTTPS 响应结果
#[derive(Debug, Clone)]
pub struct HttpsResponse {
    pub status: u16,
    /// 若服务端通过 `Set-Cookie: auth=...` 下发了新会话，则在此返回
    pub auth_cookie: Option<String>,
    pub body: String,
}

#[cfg(target_os = "horizon")]
mod ffi {
    use core::ffi::{c_char, c_int};

    extern "C" {
        pub fn vrcds_net_request_abort();
        pub fn vrcds_net_reset_abort();
        pub fn vrcds_net_is_aborted() -> bool;
        pub fn vrcds_net_cancel_p2();
        pub fn vrcds_net_clear_p2_cancel();
        pub fn vrcds_net_set_in_p2(in_p2: bool);
        pub fn vrcds_net_is_p2_cancelled() -> bool;
        pub fn vrcds_net_close_pool();
        pub fn vrcds_https_request(
            method: *const c_char,
            host: *const c_char,
            path: *const c_char,
            user_agent: *const c_char,
            cookie_header: *const c_char,
            auth_header: *const c_char,
            body_json: *const c_char,
            out_http_status: *mut c_int,
            out_auth_cookie: *mut c_char,
            out_auth_cookie_cap: usize,
            out_body: *mut c_char,
            out_body_cap: usize,
            out_body_len: *mut usize,
        ) -> c_int;
        pub fn vrcds_https_get_binary(
            host: *const c_char,
            path: *const c_char,
            user_agent: *const c_char,
            cookie_header: *const c_char,
            out_http_status: *mut c_int,
            out_redirect_url: *mut c_char,
            out_redirect_cap: usize,
            out_data: *mut u8,
            out_data_cap: usize,
            out_data_len: *mut usize,
        ) -> c_int;
    }
}

/// 通知所有正在阻塞的 3DS Socket 读写在 50ms 内立刻中断（按 START / HOME 优雅秒退必用）
#[cfg(target_os = "horizon")]
pub fn request_network_abort() {
    unsafe { ffi::vrcds_net_request_abort() };
}

#[cfg(target_os = "horizon")]
pub fn reset_network_abort() {
    unsafe { ffi::vrcds_net_reset_abort() };
}

#[cfg(target_os = "horizon")]
pub fn is_network_aborted() -> bool {
    unsafe { ffi::vrcds_net_is_aborted() }
}

/// 抢占式打断当前正在进行的 P2 后台图片下载，让用户刚点击的 P0（如好友个人简介）在 ≤50ms 内立刻插队！
#[cfg(target_os = "horizon")]
pub fn cancel_p2_download() {
    unsafe { ffi::vrcds_net_cancel_p2() };
}

#[cfg(target_os = "horizon")]
pub fn clear_p2_cancel() {
    unsafe { ffi::vrcds_net_clear_p2_cancel() };
}

#[cfg(target_os = "horizon")]
pub fn is_p2_cancelled() -> bool {
    unsafe { ffi::vrcds_net_is_p2_cancelled() }
}

#[cfg(target_os = "horizon")]
pub fn close_network_pool() {
    unsafe { ffi::vrcds_net_close_pool() };
}

/// 向 `api.vrchat.cloud` 发送一次同步 HTTPS 请求（应在后台线程调用）
#[cfg(target_os = "horizon")]
pub fn vrchat_https_request(
    method: &str,
    api_path: &str,
    user_agent: &str,
    auth_cookie: Option<&str>,
    auth_header: Option<&str>,
    body_json: Option<&str>,
    max_body_bytes: usize,
) -> Result<HttpsResponse, i32> {
    use std::ffi::CString;

    let full_path = format!("/api/1{api_path}");
    let c_method = CString::new(method).map_err(|_| -10)?;
    let c_host = CString::new("api.vrchat.cloud").map_err(|_| -10)?;
    let c_path = CString::new(full_path).map_err(|_| -10)?;
    let c_ua = CString::new(user_agent).map_err(|_| -10)?;
    let c_cookie = match auth_cookie {
        Some(c) if !c.is_empty() => CString::new(format!("auth={c}")).map_err(|_| -10)?,
        _ => CString::new("").unwrap(),
    };
    let c_auth = CString::new(auth_header.unwrap_or("")).map_err(|_| -10)?;
    let c_body = CString::new(body_json.unwrap_or("")).map_err(|_| -10)?;

    let mut status: core::ffi::c_int = 0;
    let mut cookie_buf = vec![0u8; 512];
    let mut body_buf = vec![0u8; max_body_bytes.max(4096)];
    let mut body_len: usize = 0;

    let rc = unsafe {
        ffi::vrcds_https_request(
            c_method.as_ptr(),
            c_host.as_ptr(),
            c_path.as_ptr(),
            c_ua.as_ptr(),
            c_cookie.as_ptr(),
            c_auth.as_ptr(),
            c_body.as_ptr(),
            &mut status,
            cookie_buf.as_mut_ptr() as *mut core::ffi::c_char,
            cookie_buf.len(),
            body_buf.as_mut_ptr() as *mut core::ffi::c_char,
            body_buf.len(),
            &mut body_len,
        )
    };
    if rc != 0 {
        return Err(rc);
    }

    let cookie_nul = cookie_buf.iter().position(|&b| b == 0).unwrap_or(0);
    let auth_cookie_out = if cookie_nul > 0 {
        String::from_utf8(cookie_buf[..cookie_nul].to_vec()).ok()
    } else {
        None
    };

    body_buf.truncate(body_len);
    // 合法 UTF-8 零拷贝直接转 String，免去额外 128KB 堆分配
    let body = String::from_utf8(body_buf)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());

    Ok(HttpsResponse {
        status: status.max(0) as u16,
        auth_cookie: auth_cookie_out,
        body,
    })
}

/// 下载任意 HTTPS 图片字节（自动跟踪最多 3 次 301/302 重定向，适配 VRChat CDN）
#[cfg(target_os = "horizon")]
pub fn https_download_bytes(
    full_url: &str,
    user_agent: &str,
    auth_cookie: Option<&str>,
    max_bytes: usize,
) -> Result<Vec<u8>, i32> {
    use std::ffi::CString;

    struct P2Guard;
    impl Drop for P2Guard {
        fn drop(&mut self) {
            unsafe { ffi::vrcds_net_set_in_p2(false) };
        }
    }
    unsafe { ffi::vrcds_net_set_in_p2(true) };
    let _guard = P2Guard;

    let mut current_url = full_url.to_string();
    // 缓冲移出重定向循环外，避免 302 跳转重复分配释放 128KB
    let mut redirect_buf = vec![0u8; 1024];
    let mut data_buf = vec![0u8; max_bytes];

    for _ in 0..4 {
        if is_network_aborted() || is_p2_cancelled() {
            return Err(-99);
        }
        let rest = current_url.strip_prefix("https://").ok_or(-11)?;
        let (host, path) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };

        let c_host = CString::new(host).map_err(|_| -10)?;
        let c_path = CString::new(path).map_err(|_| -10)?;
        let c_ua = CString::new(user_agent).map_err(|_| -10)?;
        // 仅向 api.vrchat.cloud 携带 auth Cookie，重定向到 CloudFront/外部 CDN 时不发送 Cookie
        let c_cookie = if host == "api.vrchat.cloud" {
            match auth_cookie {
                Some(c) if !c.is_empty() => CString::new(format!("auth={c}")).map_err(|_| -10)?,
                _ => CString::new("").unwrap(),
            }
        } else {
            CString::new("").unwrap()
        };

        let mut status: core::ffi::c_int = 0;
        redirect_buf[0] = 0;
        let mut data_len: usize = 0;

        let rc = unsafe {
            ffi::vrcds_https_get_binary(
                c_host.as_ptr(),
                c_path.as_ptr(),
                c_ua.as_ptr(),
                c_cookie.as_ptr(),
                &mut status,
                redirect_buf.as_mut_ptr() as *mut core::ffi::c_char,
                redirect_buf.len(),
                data_buf.as_mut_ptr(),
                data_buf.len(),
                &mut data_len,
            )
        };
        if rc != 0 {
            return Err(rc);
        }

        if status == 301 || status == 302 || status == 307 || status == 308 {
            let nul = redirect_buf.iter().position(|&b| b == 0).unwrap_or(0);
            if nul == 0 {
                return Err(-12);
            }
            current_url = String::from_utf8_lossy(&redirect_buf[..nul]).into_owned();
            continue;
        }
        if status == 200 {
            data_buf.truncate(data_len);
            return Ok(data_buf);
        }
        return Err(-(status as i32));
    }
    Err(-13)
}
