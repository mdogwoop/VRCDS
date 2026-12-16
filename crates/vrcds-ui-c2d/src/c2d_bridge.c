/*
 * VRCDS citro2d / PICA200 高性能硬件加速渲染桥接层
 *
 * 核心性能优化（针对 Old 3DS 268MHz ARM11 / New 3DS 804MHz+L2）：
 * 1. 启动第一时间调用 osSetSpeedupEnable(true)，在 New 3DS 上解锁 804MHz 主频与 2MB L2 缓存（Old 3DS 安全 no-op）。
 * 2. 256 槽位持久文字缓存（FNV-1a 64 位哈希 + 长度校验），静态/列表文字只在首次出现时执行 C2D_TextFontParse + C2D_TextOptimize，
 *    后续每帧直接 O(1) 复用已排版的 C2D_Text 顶点，彻底消除 60 FPS 重复解析。
 * 3. 64 槽位预分配 PICA200 纹理池（每张 64x64 RGBA4444 仅 8KB，总计 512KB）：
 *    支持直接写入已预 Swizzle 的 8KB Morton 字节（vrcds_c2d_tex_upload_morton4），复用显存对象零反复 C3D_TexDelete/Init。
 */

#include <3ds.h>
#include <citro2d.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

/* 0..63 为动态 LRU 头像/封面/徽章池；64..79 为常驻内置高清图标槽位（App Logo + 11 枚社交平台图标） */
#define MAX_TEX_SLOTS 80
#define TEXT_CACHE_SLOTS 256
#define TEXT_CACHE_GLYPHS 16384

typedef struct {
    bool allocated;
    bool used;
    uint16_t w;
    uint16_t h;
    C3D_Tex tex;
    Tex3DS_SubTexture subtex;
    C2D_Image img;
} TexSlot;

typedef struct {
    bool used;
    uint64_t hash;
    uint32_t len;
    C2D_Text text;
} TextCacheEntry;

static C3D_RenderTarget* s_top_target = NULL;
static C3D_RenderTarget* s_bot_target = NULL;
static C2D_TextBuf s_cache_buf = NULL;
static C2D_TextBuf s_fallback_buf = NULL;
static C2D_Font s_sys_font = NULL;
static int s_missing_glyph_idx = -1;
static TexSlot s_tex_slots[MAX_TEX_SLOTS];
static TextCacheEntry s_text_cache[TEXT_CACHE_SLOTS];
static uint32_t s_text_cache_count = 0;
static float s_layer_z = 0.4f;

static inline uint64_t fnv1a_str(const char* s, uint32_t* out_len) {
    uint64_t h = 0xcbf29ce484222325ULL;
    uint32_t n = 0;
    while (s[n]) {
        h ^= (uint8_t)s[n];
        h *= 0x100000001b3ULL;
        n++;
    }
    *out_len = n;
    return h;
}

static void text_cache_reset(void) {
    if (s_cache_buf) {
        C2D_TextBufClear(s_cache_buf);
    }
    memset(s_text_cache, 0, sizeof(s_text_cache));
    s_text_cache_count = 0;
}

bool vrcds_c2d_init(void) {
    /* 在 New 3DS / New 2DS XL 上立即解锁 804MHz 主频与 2MB L2 缓存（Old 3DS 上自动忽略） */
    osSetSpeedupEnable(true);
    /* 在 Old 3DS 上向系统申请 Core 1 协处理核 30% 独立算力，避免 60FPS 渲染与 TLS 握手挤在同一 268MHz 核心 */
    APT_SetAppCpuTimeLimit(30);

    if (!C3D_Init(C3D_DEFAULT_CMDBUF_SIZE)) return false;
    if (!C2D_Init(C2D_DEFAULT_MAX_OBJECTS)) {
        C3D_Fini();
        return false;
    }
    C2D_Prepare();

    s_top_target = C2D_CreateScreenTarget(GFX_TOP, GFX_LEFT);
    s_bot_target = C2D_CreateScreenTarget(GFX_BOTTOM, GFX_LEFT);
    s_cache_buf = C2D_TextBufNew(TEXT_CACHE_GLYPHS);
    s_fallback_buf = C2D_TextBufNew(2048);

    s_sys_font = C2D_FontLoadSystem(CFG_REGION_CHN);
    if (!s_sys_font) s_sys_font = C2D_FontLoadSystem(CFG_REGION_TWN);
    if (!s_sys_font) s_sys_font = C2D_FontLoadSystem(CFG_REGION_JPN);
    if (!s_sys_font) s_sys_font = C2D_FontLoadSystem(CFG_REGION_USA);
    if (s_sys_font) {
        s_missing_glyph_idx = C2D_FontGlyphIndexFromCodePoint(s_sys_font, 0xFFFF);
    }

    memset(s_tex_slots, 0, sizeof(s_tex_slots));
    text_cache_reset();

    return (s_top_target != NULL && s_bot_target != NULL && s_cache_buf != NULL && s_fallback_buf != NULL);
}

bool vrcds_c2d_has_glyph(uint32_t codepoint) {
    if (!s_sys_font) return true;
    int idx = C2D_FontGlyphIndexFromCodePoint(s_sys_font, codepoint);
    return idx >= 0 && idx != s_missing_glyph_idx;
}

void vrcds_c2d_fini(void) {
    for (int i = 0; i < MAX_TEX_SLOTS; i++) {
        if (s_tex_slots[i].allocated) {
            C3D_TexDelete(&s_tex_slots[i].tex);
            s_tex_slots[i].allocated = false;
            s_tex_slots[i].used = false;
        }
    }
    if (s_sys_font) {
        C2D_FontFree(s_sys_font);
        s_sys_font = NULL;
    }
    if (s_cache_buf) {
        C2D_TextBufDelete(s_cache_buf);
        s_cache_buf = NULL;
    }
    if (s_fallback_buf) {
        C2D_TextBufDelete(s_fallback_buf);
        s_fallback_buf = NULL;
    }
    C2D_Fini();
    C3D_Fini();
}

void vrcds_c2d_frame_begin(void) {
    if (s_fallback_buf) {
        C2D_TextBufClear(s_fallback_buf);
    }
    /* 当持久文字缓存接近上限（> 210 槽或缓冲快满）时整块回收，避免碎片化 */
    if (s_text_cache_count > 210 || (s_cache_buf && C2D_TextBufGetNumGlyphs(s_cache_buf) > (TEXT_CACHE_GLYPHS - 512))) {
        text_cache_reset();
    }
    C3D_FrameBegin(C3D_FRAME_SYNCDRAW);
}

void vrcds_c2d_target_top(uint32_t clear_color) {
    C2D_TargetClear(s_top_target, clear_color);
    C2D_SceneBegin(s_top_target);
}

void vrcds_c2d_target_bottom(uint32_t clear_color) {
    C2D_TargetClear(s_bot_target, clear_color);
    C2D_SceneBegin(s_bot_target);
}

void vrcds_c2d_frame_end(void) {
    C3D_FrameEnd(0);
}

void vrcds_c2d_set_layer(float z) {
    s_layer_z = z;
}

void vrcds_c2d_draw_rect(float x, float y, float w, float h, uint32_t color) {
    C2D_DrawRectSolid(x, y, s_layer_z, w, h, color);
}

void vrcds_c2d_draw_rect_outline(float x, float y, float w, float h, float border, uint32_t color) {
    C2D_DrawRectSolid(x, y, s_layer_z + 0.01f, w, border, color);
    C2D_DrawRectSolid(x, y + h - border, s_layer_z + 0.01f, w, border, color);
    C2D_DrawRectSolid(x, y, s_layer_z + 0.01f, border, h, color);
    C2D_DrawRectSolid(x + w - border, y, s_layer_z + 0.01f, border, h, color);
}

void vrcds_c2d_draw_circle_z(float cx, float cy, float z_offset, float radius, uint32_t color) {
    C2D_DrawCircleSolid(cx, cy, s_layer_z + z_offset, radius, color);
}

void vrcds_c2d_draw_circle(float cx, float cy, float radius, uint32_t color) {
    C2D_DrawCircleSolid(cx, cy, s_layer_z + 0.02f, radius, color);
}

void vrcds_c2d_draw_text(float x, float y, float scale, uint32_t color, bool centered, const char* utf8) {
    if (!utf8 || !utf8[0] || !s_cache_buf) return;
    uint32_t flags = C2D_WithColor | (centered ? C2D_AlignCenter : 0);

    uint32_t len = 0;
    uint64_t h = fnv1a_str(utf8, &len);
    uint32_t idx = (uint32_t)(h & (TEXT_CACHE_SLOTS - 1));

    /* 线性探测最多 8 步命中持久文字缓存 */
    for (uint32_t probe = 0; probe < 8; probe++) {
        TextCacheEntry* e = &s_text_cache[(idx + probe) & (TEXT_CACHE_SLOTS - 1)];
        if (e->used) {
            if (e->hash == h && e->len == len) {
                C2D_DrawText(&e->text, flags, x, y, s_layer_z + 0.05f, scale, scale, color);
                return;
            }
        } else {
            /* 未命中：仅此一次解析与优化，后续帧零开销直接复用 */
            if (s_sys_font) {
                C2D_TextFontParse(&e->text, s_sys_font, s_cache_buf, utf8);
            } else {
                C2D_TextParse(&e->text, s_cache_buf, utf8);
            }
            C2D_TextOptimize(&e->text);
            e->hash = h;
            e->len = len;
            e->used = true;
            s_text_cache_count++;
            C2D_DrawText(&e->text, flags, x, y, s_layer_z + 0.05f, scale, scale, color);
            return;
        }
    }

    /* 极端哈希冲突时回退到单帧临时缓冲 */
    C2D_Text tmp;
    if (s_sys_font) {
        C2D_TextFontParse(&tmp, s_sys_font, s_fallback_buf, utf8);
    } else {
        C2D_TextParse(&tmp, s_fallback_buf, utf8);
    }
    C2D_TextOptimize(&tmp);
    C2D_DrawText(&tmp, flags, x, y, s_layer_z + 0.05f, scale, scale, color);
}

/* 确保纹理槽位已分配同尺寸 GPU_RGBA4 内存（复用现有缓冲，零反复 C3D_TexDelete/Init） */
static TexSlot* ensure_tex_slot(uint32_t slot, uint32_t w, uint32_t h) {
    if (slot >= MAX_TEX_SLOTS || w < 8 || h < 8 || (w & (w - 1)) != 0 || (h & (h - 1)) != 0) {
        return NULL;
    }
    TexSlot* s = &s_tex_slots[slot];
    if (!s->allocated || s->w != w || s->h != h) {
        if (s->allocated) {
            C3D_TexDelete(&s->tex);
            s->allocated = false;
            s->used = false;
        }
        if (!C3D_TexInit(&s->tex, (u16)w, (u16)h, GPU_RGBA4)) {
            return NULL;
        }
        C3D_TexSetFilter(&s->tex, GPU_LINEAR, GPU_LINEAR);
        C3D_TexSetWrap(&s->tex, GPU_CLAMP_TO_EDGE, GPU_CLAMP_TO_EDGE);
        s->w = (uint16_t)w;
        s->h = (uint16_t)h;
        s->subtex.width = (u16)w;
        s->subtex.height = (u16)h;
        s->subtex.left = 0.0f;
        s->subtex.top = 1.0f;
        s->subtex.right = 1.0f;
        s->subtex.bottom = 0.0f;
        s->img.tex = &s->tex;
        s->img.subtex = &s->subtex;
        s->allocated = true;
    }
    return s;
}

/*
 * 极速直传：将已预 Swizzle 的 PICA200 Morton RGBA4444 字节（64x64 仅 8KB）直接拷贝到纹理槽位，
 * 零像素循环、零量化计算、零显存重分配！
 */
bool vrcds_c2d_tex_upload_morton4(uint32_t slot, uint32_t w, uint32_t h, const uint8_t* morton_rgba4) {
    if (!morton_rgba4) return false;
    TexSlot* s = ensure_tex_slot(slot, w, h);
    if (!s) return false;
    size_t byte_len = (size_t)w * (size_t)h * 2;
    memcpy(s->tex.data, morton_rgba4, byte_len);
    GSPGPU_FlushDataCache(s->tex.data, byte_len);
    s->used = true;
    return true;
}

void vrcds_c2d_draw_tex(uint32_t slot, float x, float y, float draw_w, float draw_h) {
    if (slot >= MAX_TEX_SLOTS || !s_tex_slots[slot].used) return;
    TexSlot* s = &s_tex_slots[slot];
    float sx = draw_w / (float)s->subtex.width;
    float sy = draw_h / (float)s->subtex.height;
    /* Z 设为 +0.028f，严格高于矩形底框(+0.00)与占位圆(+0.02)，低于状态灯(+0.038)和文字(+0.05) */
    C2D_DrawImageAt(s->img, x, y, s_layer_z + 0.028f, NULL, sx, sy);
}

void vrcds_c2d_draw_line(float x0, float y0, float x1, float y1, float thickness, uint32_t color) {
    C2D_DrawLine(x0, y0, color, x1, y1, color, thickness, s_layer_z + 0.045f);
}

/*
 * 安全启动 3DS 系统软键盘（彻底修复 citro2d 下 aptConvertScreenForCapture 抓屏崩溃）：
 * 先同步等待 PICA200 GPU 完成上一帧传输并等 VBlank，再用原生 libctru SwkbdState 启动，
 * 避免 Rust ctru::Gfx 句柄与 citro3d 显存状态冲突引发 Data Abort。
 */
bool vrcds_c2d_swkbd_input(int kind, const char* hint, bool password, char* out_buf, size_t out_cap) {
    if (!out_buf || out_cap < 2) return false;
    out_buf[0] = '\0';

    C3D_FrameSync();
    gspWaitForVBlank();

    SwkbdState swkbd;
    SwkbdType sw_type = (kind == 1) ? SWKBD_TYPE_NUMPAD : SWKBD_TYPE_NORMAL;
    swkbdInit(&swkbd, sw_type, 2, -1);
    swkbdSetFeatures(&swkbd, SWKBD_DARKEN_TOP_SCREEN);
    if (hint && hint[0]) {
        swkbdSetHintText(&swkbd, hint);
    }
    if (password) {
        swkbdSetPasswordMode(&swkbd, SWKBD_PASSWORD_HIDE_DELAY);
    }
    swkbdSetValidation(&swkbd, SWKBD_NOTEMPTY_NOTBLANK, 0, 0);

    SwkbdButton btn = swkbdInputText(&swkbd, out_buf, out_cap);
    return btn == SWKBD_BUTTON_RIGHT && out_buf[0] != '\0';
}

/* 读取 3DS 系统语言（CFG_LANGUAGE_JP=0, EN=1, ZH=6, TW=11） */
uint8_t vrcds_c2d_get_system_language(void) {
    u8 lang = CFG_LANGUAGE_EN;
    if (R_SUCCEEDED(cfguInit())) {
        CFGU_GetSystemLanguage(&lang);
        cfguExit();
    }
    return (uint8_t)lang;
}
