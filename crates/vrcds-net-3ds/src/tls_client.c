/*
 * VRCDS Nintendo 3DS 工业级 libcurl + mbedTLS + zlib 持久化 HTTPS 客户端
 *
 * 借鉴 ThirdTube / FourthTube / Universal-Updater / 3hs 等 3DS 大图高并发自制软件架构：
 * 1. 全局持久化复用单个 CURL* easy handle（curl_easy_reset 保留 Keep-Alive 连接池、TLS Session 与 DNS 缓存）。
 * 2. CURLOPT_MAXCONNECTS = 3：精准覆盖 api.vrchat.cloud + CloudFront 图片 CDN + assets.vrchat.com，
 *    全程仅占用 2~3 个 3DS soc:u Socket，彻底根治 3DS TIME_WAIT 槽位耗尽导致“固定数量后全挂”的死结！
 * 3. 开启 gzip 压缩传输（JSON 体积缩小 5~8 倍）+ 16KB 小缓冲适配 Old 3DS 64MB RAM。
 * 4. 原生 CURLOPT_XFERINFOFUNCTION 进度回调检测纯内存原子标志：
 *    零跨线程 soc:u IPC 调用（彻底杜绝冻屏死锁），支持 ≤50ms P0 抢占让路与秒级退出。
 */

#include <3ds.h>
#include <curl/curl.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* 纯内存原子标志：主线程仅写原子变量，绝不跨线程调用 soc:u 或 libcurl */
static atomic_bool s_net_abort = false;
static atomic_bool s_p2_cancel = false;
static atomic_bool s_in_p2 = false;

static bool s_curl_global_inited = false;
static CURL* s_curl = NULL;

static inline bool should_cancel_current(void) {
    return atomic_load(&s_net_abort) || (atomic_load(&s_in_p2) && atomic_load(&s_p2_cancel));
}

static bool ensure_curl_ready(void) {
    if (!s_curl_global_inited) {
        if (curl_global_init(CURL_GLOBAL_DEFAULT) != CURLE_OK) {
            return false;
        }
        s_curl_global_inited = true;
    }
    if (!s_curl) {
        s_curl = curl_easy_init();
        if (!s_curl) return false;
    }
    return true;
}

void vrcds_net_request_abort(void) {
    atomic_store(&s_net_abort, true);
}

void vrcds_net_reset_abort(void) {
    atomic_store(&s_net_abort, false);
    atomic_store(&s_p2_cancel, false);
    atomic_store(&s_in_p2, false);
}

bool vrcds_net_is_aborted(void) {
    return atomic_load(&s_net_abort);
}

void vrcds_net_cancel_p2(void) {
    atomic_store(&s_p2_cancel, true);
}

void vrcds_net_clear_p2_cancel(void) {
    atomic_store(&s_p2_cancel, false);
}

void vrcds_net_set_in_p2(bool in_p2) {
    atomic_store(&s_in_p2, in_p2);
}

bool vrcds_net_is_p2_cancelled(void) {
    return atomic_load(&s_p2_cancel);
}

/* 仅由网络工作线程（ResetSession）或主线程在工作线程退出后安全调用 */
void vrcds_net_close_pool(void) {
    if (s_curl) {
        curl_easy_cleanup(s_curl);
        s_curl = NULL;
    }
}

/* libcurl 进度回调：高频检查退出/P2 抢占标志，返回非 0 即可安全中止当前传输 */
static int xfer_progress_cb(
    void* clientp,
    curl_off_t dltotal,
    curl_off_t dlnow,
    curl_off_t ultotal,
    curl_off_t ulnow
) {
    (void)clientp;
    (void)dltotal;
    (void)dlnow;
    (void)ultotal;
    (void)ulnow;
    return should_cancel_current() ? 1 : 0;
}

typedef struct {
    uint8_t* buf;
    size_t cap;
    size_t len;
    bool keep_nul;
} WriteCtx;

static size_t write_body_cb(char* ptr, size_t size, size_t nmemb, void* userdata) {
    size_t total = size * nmemb;
    if (should_cancel_current()) return 0;
    WriteCtx* ctx = (WriteCtx*)userdata;
    if (!ctx || !ctx->buf || ctx->cap == 0) return total;

    size_t limit = ctx->keep_nul ? (ctx->cap - 1) : ctx->cap;
    if (ctx->len < limit) {
        size_t copy_n = total;
        if (ctx->len + copy_n > limit) {
            copy_n = limit - ctx->len;
        }
        memcpy(ctx->buf + ctx->len, ptr, copy_n);
        ctx->len += copy_n;
    }
    /* 始终返回 total，避免截断时 libcurl 误判写入失败而强制撕毁 Keep-Alive 连接 */
    return total;
}

/* 大小写不敏感前缀匹配 */
static bool starts_with_ci(const char* s, size_t slen, const char* prefix) {
    size_t plen = strlen(prefix);
    if (slen < plen) return false;
    for (size_t i = 0; i < plen; i++) {
        char a = s[i];
        char b = prefix[i];
        if (a >= 'A' && a <= 'Z') a += 32;
        if (b >= 'A' && b <= 'Z') b += 32;
        if (a != b) return false;
    }
    return true;
}

typedef struct {
    char* out_cookie;
    size_t out_cookie_cap;
    char* out_location;
    size_t out_location_cap;
} HeaderCtx;

static size_t header_parse_cb(char* buffer, size_t size, size_t nitems, void* userdata) {
    size_t total = size * nitems;
    HeaderCtx* ctx = (HeaderCtx*)userdata;
    if (!ctx) return total;

    /* 提取 Set-Cookie: auth=... */
    if (ctx->out_cookie && ctx->out_cookie_cap > 1 && starts_with_ci(buffer, total, "set-cookie:")) {
        const char* p = buffer + 11;
        const char* end = buffer + total;
        while (p < end && (*p == ' ' || *p == '\t')) p++;
        if ((size_t)(end - p) >= 5 && memcmp(p, "auth=", 5) == 0) {
            const char* val_start = p + 5;
            const char* val_end = val_start;
            while (val_end < end && *val_end != ';' && *val_end != '\r' && *val_end != '\n') {
                val_end++;
            }
            size_t clen = (size_t)(val_end - val_start);
            if (clen >= ctx->out_cookie_cap) clen = ctx->out_cookie_cap - 1;
            memcpy(ctx->out_cookie, val_start, clen);
            ctx->out_cookie[clen] = '\0';
        }
    }

    /* 提取 Location: ...（用于 301/302/307/308 图片 CDN 重定向） */
    if (ctx->out_location && ctx->out_location_cap > 1 && starts_with_ci(buffer, total, "location:")) {
        const char* p = buffer + 9;
        const char* end = buffer + total;
        while (p < end && (*p == ' ' || *p == '\t')) p++;
        const char* val_end = p;
        while (val_end < end && *val_end != '\r' && *val_end != '\n') {
            val_end++;
        }
        size_t llen = (size_t)(val_end - p);
        if (llen >= ctx->out_location_cap) llen = ctx->out_location_cap - 1;
        memcpy(ctx->out_location, p, llen);
        ctx->out_location[llen] = '\0';
    }

    return total;
}

static void apply_common_curl_opts(CURL* c, const char* url, const char* user_agent, bool enable_gzip) {
    curl_easy_reset(c);
    curl_easy_setopt(c, CURLOPT_URL, url);
    curl_easy_setopt(c, CURLOPT_USERAGENT, user_agent ? user_agent : "VRCDS/0.1");
    curl_easy_setopt(c, CURLOPT_HTTP_VERSION, CURL_HTTP_VERSION_1_1);
    curl_easy_setopt(c, CURLOPT_MAXCONNECTS, 3L);
    curl_easy_setopt(c, CURLOPT_FORBID_REUSE, 0L);
    curl_easy_setopt(c, CURLOPT_FRESH_CONNECT, 0L);
    curl_easy_setopt(c, CURLOPT_BUFFERSIZE, 16384L);
    curl_easy_setopt(c, CURLOPT_TCP_NODELAY, 1L);
    curl_easy_setopt(c, CURLOPT_NOSIGNAL, 1L);
    curl_easy_setopt(c, CURLOPT_IPRESOLVE, CURL_IPRESOLVE_V4);
    curl_easy_setopt(c, CURLOPT_DNS_CACHE_TIMEOUT, 300L);
    curl_easy_setopt(c, CURLOPT_SSL_VERIFYPEER, 0L);
    curl_easy_setopt(c, CURLOPT_SSL_VERIFYHOST, 0L);
    curl_easy_setopt(c, CURLOPT_FOLLOWLOCATION, 0L);
    curl_easy_setopt(c, CURLOPT_CONNECTTIMEOUT, 6L);
    curl_easy_setopt(c, CURLOPT_TIMEOUT, 12L);
    curl_easy_setopt(c, CURLOPT_LOW_SPEED_LIMIT, 100L);
    curl_easy_setopt(c, CURLOPT_LOW_SPEED_TIME, 6L);
    curl_easy_setopt(c, CURLOPT_NOPROGRESS, 0L);
    curl_easy_setopt(c, CURLOPT_XFERINFOFUNCTION, xfer_progress_cb);
    if (enable_gzip) {
        curl_easy_setopt(c, CURLOPT_ACCEPT_ENCODING, "gzip");
    }
}

/*
 * 执行一次同步 HTTPS API 请求（持久化 Keep-Alive 连接池 + gzip 压缩）
 */
int vrcds_https_request(
    const char* method,
    const char* host,
    const char* path,
    const char* user_agent,
    const char* cookie_header,
    const char* auth_header,
    const char* body_json,
    int* out_http_status,
    char* out_auth_cookie,
    size_t out_auth_cookie_cap,
    char* out_body,
    size_t out_body_cap,
    size_t* out_body_len
) {
    if (out_http_status) *out_http_status = 0;
    if (out_auth_cookie && out_auth_cookie_cap > 0) out_auth_cookie[0] = '\0';
    if (out_body_len) *out_body_len = 0;
    if (out_body && out_body_cap > 0) out_body[0] = '\0';

    if (should_cancel_current()) return -99;
    if (!ensure_curl_ready()) return -2;

    char url[1024];
    int n = snprintf(url, sizeof(url), "https://%s%s", host, path);
    if (n < 0 || (size_t)n >= sizeof(url)) return -7;

    apply_common_curl_opts(s_curl, url, user_agent, true);

    if (strcmp(method, "POST") == 0) {
        curl_easy_setopt(s_curl, CURLOPT_POST, 1L);
    } else if (strcmp(method, "GET") != 0) {
        curl_easy_setopt(s_curl, CURLOPT_CUSTOMREQUEST, method);
    }

    struct curl_slist* headers = NULL;
    headers = curl_slist_append(headers, "Accept: application/json");
    if (cookie_header && cookie_header[0] != '\0') {
        char hbuf[640];
        snprintf(hbuf, sizeof(hbuf), "Cookie: %s", cookie_header);
        headers = curl_slist_append(headers, hbuf);
    }
    if (auth_header && auth_header[0] != '\0') {
        char abuf[512];
        snprintf(abuf, sizeof(abuf), "Authorization: %s", auth_header);
        headers = curl_slist_append(headers, abuf);
    }
    size_t body_len = body_json ? strlen(body_json) : 0;
    if (body_len > 0) {
        headers = curl_slist_append(headers, "Content-Type: application/json;charset=utf-8");
        curl_easy_setopt(s_curl, CURLOPT_POSTFIELDS, body_json);
        curl_easy_setopt(s_curl, CURLOPT_POSTFIELDSIZE, (long)body_len);
    } else if (strcmp(method, "POST") == 0) {
        curl_easy_setopt(s_curl, CURLOPT_POSTFIELDS, "");
        curl_easy_setopt(s_curl, CURLOPT_POSTFIELDSIZE, 0L);
    }
    curl_easy_setopt(s_curl, CURLOPT_HTTPHEADER, headers);

    WriteCtx wctx = { (uint8_t*)out_body, out_body_cap, 0, true };
    HeaderCtx hctx = { out_auth_cookie, out_auth_cookie_cap, NULL, 0 };
    curl_easy_setopt(s_curl, CURLOPT_WRITEFUNCTION, write_body_cb);
    curl_easy_setopt(s_curl, CURLOPT_WRITEDATA, &wctx);
    curl_easy_setopt(s_curl, CURLOPT_HEADERFUNCTION, header_parse_cb);
    curl_easy_setopt(s_curl, CURLOPT_HEADERDATA, &hctx);

    CURLcode res = curl_easy_perform(s_curl);
    curl_slist_free_all(headers);

    if (res == CURLE_ABORTED_BY_CALLBACK || should_cancel_current()) {
        return -99;
    }
    if (res != CURLE_OK) {
        return -(1000 + (int)res);
    }

    long http_code = 0;
    curl_easy_getinfo(s_curl, CURLINFO_RESPONSE_CODE, &http_code);
    if (out_http_status) *out_http_status = (int)http_code;
    if (out_body && out_body_cap > 0) {
        out_body[wctx.len < out_body_cap ? wctx.len : (out_body_cap - 1)] = '\0';
    }
    if (out_body_len) *out_body_len = wctx.len;
    return 0;
}

/*
 * 二进制 HTTPS GET（持久化 Keep-Alive 连接池，专用于下载 VRChat 64px 缩略图与透明徽章）
 */
int vrcds_https_get_binary(
    const char* host,
    const char* path,
    const char* user_agent,
    const char* cookie_header,
    int* out_http_status,
    char* out_redirect_url,
    size_t out_redirect_cap,
    uint8_t* out_data,
    size_t out_data_cap,
    size_t* out_data_len
) {
    if (out_http_status) *out_http_status = 0;
    if (out_redirect_url && out_redirect_cap > 0) out_redirect_url[0] = '\0';
    if (out_data_len) *out_data_len = 0;

    if (should_cancel_current()) return -99;
    if (!ensure_curl_ready()) return -2;

    char url[1536];
    int n = snprintf(url, sizeof(url), "https://%s%s", host, path);
    if (n < 0 || (size_t)n >= sizeof(url)) return -7;

    apply_common_curl_opts(s_curl, url, user_agent, false);

    struct curl_slist* headers = NULL;
    headers = curl_slist_append(headers, "Accept: image/png,*/*");
    if (cookie_header && cookie_header[0] != '\0') {
        char hbuf[640];
        snprintf(hbuf, sizeof(hbuf), "Cookie: %s", cookie_header);
        headers = curl_slist_append(headers, hbuf);
    }
    curl_easy_setopt(s_curl, CURLOPT_HTTPHEADER, headers);

    WriteCtx wctx = { out_data, out_data_cap, 0, false };
    HeaderCtx hctx = { NULL, 0, out_redirect_url, out_redirect_cap };
    curl_easy_setopt(s_curl, CURLOPT_WRITEFUNCTION, write_body_cb);
    curl_easy_setopt(s_curl, CURLOPT_WRITEDATA, &wctx);
    curl_easy_setopt(s_curl, CURLOPT_HEADERFUNCTION, header_parse_cb);
    curl_easy_setopt(s_curl, CURLOPT_HEADERDATA, &hctx);

    CURLcode res = curl_easy_perform(s_curl);
    curl_slist_free_all(headers);

    if (res == CURLE_ABORTED_BY_CALLBACK || should_cancel_current()) {
        return -99;
    }
    if (res != CURLE_OK) {
        return -(1000 + (int)res);
    }

    long http_code = 0;
    curl_easy_getinfo(s_curl, CURLINFO_RESPONSE_CODE, &http_code);
    if (out_http_status) *out_http_status = (int)http_code;
    if (out_data_len) *out_data_len = wctx.len;
    return 0;
}
