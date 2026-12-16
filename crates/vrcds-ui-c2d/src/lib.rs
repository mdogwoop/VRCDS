//! VRCDS `citro2d` 双屏硬件渲染安全封装

/// 构造 `citro2d` ABGR32 颜色值（与 `C2D_Color32(r, g, b, a)` 一致）
#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24)
}

/// VRCDS 暗色高对比主题色板（严格对应 Figma Variables）
pub mod theme {
    use super::rgba;

    pub const BG_BASE: u32 = rgba(0x0D, 0x11, 0x17, 0xFF);
    pub const BG_SURFACE: u32 = rgba(0x16, 0x1D, 0x29, 0xFF);
    pub const BG_ELEVATED: u32 = rgba(0x1F, 0x2A, 0x3C, 0xFF);
    pub const BG_SELECTED: u32 = rgba(0x24, 0x36, 0x52, 0xFF);
    pub const BORDER_SUBTLE: u32 = rgba(0x2A, 0x37, 0x4C, 0xFF);
    pub const BORDER_FOCUS: u32 = rgba(0x38, 0xBD, 0xF8, 0xFF);
    pub const TEXT_PRIMARY: u32 = rgba(0xF1, 0xF5, 0xF9, 0xFF);
    pub const TEXT_SECONDARY: u32 = rgba(0x94, 0xA3, 0xB8, 0xFF);
    pub const ACCENT_CYAN: u32 = rgba(0x38, 0xBD, 0xF8, 0xFF);
    pub const QR_LIGHT: u32 = rgba(0xF5, 0xF8, 0xFC, 0xFF);
    pub const QR_DARK: u32 = rgba(0x0F, 0x14, 0x1E, 0xFF);
}

#[cfg(target_os = "horizon")]
mod ffi {
    extern "C" {
        pub fn vrcds_c2d_init() -> bool;
        pub fn vrcds_c2d_has_glyph(codepoint: u32) -> bool;
        pub fn vrcds_c2d_fini();
        pub fn vrcds_c2d_frame_begin();
        pub fn vrcds_c2d_target_top(clear_color: u32);
        pub fn vrcds_c2d_target_bottom(clear_color: u32);
        pub fn vrcds_c2d_frame_end();
        pub fn vrcds_c2d_set_layer(z: f32);
        pub fn vrcds_c2d_draw_rect(x: f32, y: f32, w: f32, h: f32, color: u32);
        pub fn vrcds_c2d_draw_rect_outline(x: f32, y: f32, w: f32, h: f32, border: f32, color: u32);
        pub fn vrcds_c2d_draw_circle(cx: f32, cy: f32, radius: f32, color: u32);
        pub fn vrcds_c2d_draw_circle_z(cx: f32, cy: f32, z_offset: f32, radius: f32, color: u32);
        pub fn vrcds_c2d_draw_text(
            x: f32,
            y: f32,
            scale: f32,
            color: u32,
            centered: bool,
            utf8: *const core::ffi::c_char,
        );
        pub fn vrcds_c2d_tex_upload_morton4(slot: u32, w: u32, h: u32, morton_rgba4: *const u8) -> bool;
        pub fn vrcds_c2d_draw_tex(slot: u32, x: f32, y: f32, draw_w: f32, draw_h: f32);
        pub fn vrcds_c2d_draw_line(x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: u32);
        pub fn vrcds_c2d_swkbd_input(
            kind: core::ffi::c_int,
            hint: *const core::ffi::c_char,
            password: bool,
            out_buf: *mut core::ffi::c_char,
            out_cap: usize,
        ) -> bool;
        pub fn vrcds_c2d_get_system_language() -> u8;
    }
}

/// 读取 Nintendo 3DS 系统语言代码（`CFG_LANGUAGE_JP=0`, `EN=1`, `ZH=6`, `TW=11`）
#[cfg(target_os = "horizon")]
pub fn system_language() -> u8 {
    unsafe { ffi::vrcds_c2d_get_system_language() }
}

/// 3DS `citro2d` 双屏渲染器句柄（RAII 自动释放）
#[cfg(target_os = "horizon")]
pub struct C2dRenderer;

/// 将 VRChat API 常见的 Unicode 同形替代标点归一化为 3DS 系统字库 100% 支持的标准字符
///
/// 背景：VRChat 后端出于过滤目的，会把简介/世界名中的 `.` `:` `/` `!` 等替换为
/// `U+2024 (․)`、`U+02F8 (˸)`、`U+2044 (⁄)`、`U+01C3 (ǃ)` 等生僻同形字，
/// 3DS 系统字库不含这些码点会导致字符直接消失。归一化后即可清晰显示；
/// 其余超出 BMP 的 Emoji / 特殊符号统一替换为豆腐块 `□`。
pub fn sanitize_for_3ds_font(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            // 句点同形字
            '\u{2024}' | '\u{FE52}' | '\u{FF0E}' => out.push('.'),
            // 冒号同形字（VRChat 常见 U+02F8）
            '\u{02F8}' | '\u{2236}' | '\u{FE55}' | '\u{FF1A}' => out.push(':'),
            // 斜杠同形字（VRChat 常见 U+2044 / U+2215 / U+FF0F）
            '\u{2044}' | '\u{2215}' | '\u{29F8}' | '\u{FF0F}' => out.push('/'),
            '\u{FF3C}' | '\u{29F9}' => out.push('\\'),
            // 感叹号同形字（VRChat 常见 U+01C3 / U+FF01 / U+FE57）
            '\u{01C3}' | '\u{FF01}' | '\u{FE57}' | '\u{2757}' | '\u{2755}' => out.push('!'),
            // 问号同形字
            '\u{FF1F}' | '\u{FE56}' | '\u{2753}' | '\u{2754}' => out.push('?'),
            // 竖线与括号同形字
            '\u{FF5C}' | '\u{2223}' | '\u{2502}' => out.push('|'),
            '\u{FF08}' => out.push('('),
            '\u{FF09}' => out.push(')'),
            '\u{FF3B}' => out.push('['),
            '\u{FF3D}' => out.push(']'),
            // 波浪号 / 破折号 / 减号
            '\u{FF5E}' | '\u{301C}' => out.push('~'),
            '\u{2013}' | '\u{2014}' | '\u{2212}' | '\u{FF0D}' => out.push('-'),
            // 引号
            '\u{201C}' | '\u{201D}' | '\u{FF02}' => out.push('"'),
            '\u{2018}' | '\u{2019}' | '\u{FF07}' => out.push('\''),
            // 中圆点统一
            '\u{2022}' | '\u{30FB}' | '\u{2219}' => out.push('·'),
            // 常见全角逗号/空格
            '\u{3000}' => out.push(' '),
            // 忽略控制字符与零宽字符
            '\u{200B}'..='\u{200F}' | '\u{FE0E}' | '\u{FE0F}' | '\r' => {}
            // 3DS 系统字库只支持 BMP（<= U+FFFF），所有 Emoji/非 BMP 字符统一显示豆腐块 □
            c if (c as u32) > 0xFFFF => out.push('□'),
            // 保留其余正常字符（ASCII、中文、日文假名等）
            c => out.push(c),
        }
    }
    out
}

/// 16 KiB BMP 字形存在性位图缓存（仅主线程访问）：
/// 65,536 个 BMP 码点只需 8 KiB(已查询) + 8 KiB(有字形)，彻底消除每帧数万次跨 FFI 查字库！
#[cfg(target_os = "horizon")]
static mut GLYPH_SEEN: [u8; 8192] = [0; 8192];
#[cfg(target_os = "horizon")]
static mut GLYPH_OK: [u8; 8192] = [0; 8192];

#[cfg(target_os = "horizon")]
#[inline]
fn cached_has_glyph(cp: u32) -> bool {
    if cp > 0xFFFF {
        return false;
    }
    let byte_idx = (cp >> 3) as usize;
    let mask = 1u8 << (cp & 7);
    unsafe {
        if (GLYPH_SEEN[byte_idx] & mask) != 0 {
            return (GLYPH_OK[byte_idx] & mask) != 0;
        }
        let ok = ffi::vrcds_c2d_has_glyph(cp);
        GLYPH_SEEN[byte_idx] |= mask;
        if ok {
            GLYPH_OK[byte_idx] |= mask;
        }
        ok
    }
}

#[cfg(target_os = "horizon")]
impl C2dRenderer {
    pub fn init() -> Option<Self> {
        if unsafe { ffi::vrcds_c2d_init() } {
            Some(Self)
        } else {
            None
        }
    }

    pub fn frame_begin(&self) {
        unsafe { ffi::vrcds_c2d_frame_begin() };
    }

    pub fn begin_top(&self, clear_color: u32) {
        unsafe { ffi::vrcds_c2d_target_top(clear_color) };
    }

    pub fn begin_bottom(&self, clear_color: u32) {
        unsafe { ffi::vrcds_c2d_target_bottom(clear_color) };
    }

    pub fn frame_end(&self) {
        unsafe { ffi::vrcds_c2d_frame_end() };
    }

    /// 设置后续绘制的 Z 深度层级（列表内容用 0.4，顶栏/底栏硬遮罩用 0.8，彻底避免文字穿帮）
    pub fn set_layer(&self, z: f32) {
        unsafe { ffi::vrcds_c2d_set_layer(z) };
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        unsafe { ffi::vrcds_c2d_draw_rect(x, y, w, h, color) };
    }

    pub fn rect_outline(&self, x: f32, y: f32, w: f32, h: f32, border: f32, color: u32) {
        unsafe { ffi::vrcds_c2d_draw_rect_outline(x, y, w, h, border, color) };
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        unsafe { ffi::vrcds_c2d_draw_circle(cx, cy, radius, color) };
    }

    pub fn circle_over(&self, cx: f32, cy: f32, radius: f32, color: u32) {
        unsafe { ffi::vrcds_c2d_draw_circle_z(cx, cy, 0.038, radius, color) };
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color: u32) {
        unsafe { ffi::vrcds_c2d_draw_line(x0, y0, x1, y1, thickness, color) };
    }

    /// 安全弹出 3DS 系统软键盘（kind: 0=普通键盘, 1=数字键盘）
    pub fn swkbd_input(&self, numpad: bool, hint: &str, password: bool) -> Option<String> {
        let c_hint = std::ffi::CString::new(hint).ok()?;
        let mut buf = vec![0u8; 256];
        let ok = unsafe {
            ffi::vrcds_c2d_swkbd_input(
                if numpad { 1 } else { 0 },
                c_hint.as_ptr(),
                password,
                buf.as_mut_ptr() as *mut core::ffi::c_char,
                buf.len(),
            )
        };
        if !ok {
            return None;
        }
        let nul = buf.iter().position(|&b| b == 0).unwrap_or(0);
        let s = String::from_utf8_lossy(&buf[..nul]).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    pub fn text(&self, x: f32, y: f32, scale: f32, color: u32, centered: bool, s: &str) {
        if s.is_empty() {
            return;
        }
        let normalized = sanitize_for_3ds_font(s);
        let mut buf: Vec<u8> = Vec::with_capacity(normalized.len() + 1);
        for ch in normalized.chars() {
            let c = if ch == ' ' || ch == '\n' || ch == '\t' || cached_has_glyph(ch as u32) {
                ch
            } else {
                '□'
            };
            if c != '\0' {
                let mut tmp = [0u8; 4];
                buf.extend_from_slice(c.encode_utf8(&mut tmp).as_bytes());
            }
        }
        buf.push(0);
        unsafe {
            ffi::vrcds_c2d_draw_text(
                x,
                y,
                scale,
                color,
                centered,
                buf.as_ptr() as *const core::ffi::c_char,
            );
        }
    }

    /// 极速直传已预 Swizzle 的 8KB PICA200 Morton RGBA4444 纹理（64×64）
    pub fn upload_tex_morton4(&self, slot: u32, w: u32, h: u32, morton_rgba4: &[u8]) -> bool {
        let Some(expected) = (w as usize)
            .checked_mul(h as usize)
            .and_then(|px| px.checked_mul(2))
        else {
            return false;
        };
        if morton_rgba4.len() < expected {
            return false;
        }
        unsafe { ffi::vrcds_c2d_tex_upload_morton4(slot, w, h, morton_rgba4.as_ptr()) }
    }

    /// 在指定矩形区域绘制已上传的硬件纹理
    pub fn draw_tex(&self, slot: u32, x: f32, y: f32, draw_w: f32, draw_h: f32) {
        unsafe { ffi::vrcds_c2d_draw_tex(slot, x, y, draw_w, draw_h) };
    }
}

#[cfg(target_os = "horizon")]
impl Drop for C2dRenderer {
    fn drop(&mut self) {
        unsafe { ffi::vrcds_c2d_fini() };
    }
}
