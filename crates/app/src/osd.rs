//! The on-screen display: a small bar that shows which channel changed, its level and whether it
//! is muted. It is drawn into a bitmap here (so it looks right and can be tested anywhere) and
//! shown in a layered, click-through window on the chosen monitor, which keeps working while the
//! main window is hidden in the tray.

#![allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
#![cfg_attr(not(windows), allow(dead_code))]

use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use std::sync::OnceLock;
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Logical size of the bar; multiplied by the monitor's scale.
pub const WIDTH: f32 = 330.0;
/// Height of the on-screen display.
pub const HEIGHT: f32 = 84.0;

/// The seven places the bar can sit.
pub const POSITIONS: [(&str, &str); 7] = [
    ("top-left", "Top left"),
    ("top-center", "Top centre"),
    ("top-right", "Top right"),
    ("center", "Centre"),
    ("bottom-left", "Bottom left"),
    ("bottom-center", "Bottom centre"),
    ("bottom-right", "Bottom right"),
];

/// Colours, as the settings hold them.
#[derive(Clone, Debug)]
pub struct Look {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub accent: [u8; 3],
}

impl Look {
    /// Colours from the saved text values, with defaults for unreadable ones.
    pub fn from_settings(bg: &str, fg: &str, accent: &str) -> Self {
        Self {
            background: parse_hex(bg).unwrap_or([0x20, 0x22, 0x26]),
            foreground: parse_hex(fg).unwrap_or([0xf2, 0xf2, 0xf2]),
            accent: parse_hex(accent).unwrap_or([0xff, 0x88, 0x00]),
        }
    }
}

/// What the bar shows.
pub struct View<'a> {
    pub name: &'a str,
    /// 0..=1
    pub volume: f32,
    pub muted: bool,
    /// The channel controls a light: a bulb instead of a speaker, "OFF" instead of "MUTED".
    pub light: bool,
}

/// A finished bitmap: premultiplied RGBA, row by row.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Read "#RRGGBB".
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// A colour as "#rrggbb".
pub fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A monitor's rectangle in physical pixels, and its scale (1.0 = 96 dpi).
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub primary: bool,
}

/// Top-left corner for a bar of `size` pixels on `monitor`.
pub fn place(monitor: &MonitorRect, size: (u32, u32), position: &str, margin: i32) -> (i32, i32) {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let left = monitor.x + margin;
    let right = monitor.x + monitor.width - w - margin;
    let cx = monitor.x + (monitor.width - w) / 2;
    let top = monitor.y + margin;
    let bottom = monitor.y + monitor.height - h - margin;
    let cy = monitor.y + (monitor.height - h) / 2;
    match position {
        "top-left" => (left, top),
        "top-center" => (cx, top),
        "top-right" => (right, top),
        "center" => (cx, cy),
        "bottom-left" => (left, bottom),
        "bottom-right" => (right, bottom),
        _ => (cx, bottom),
    }
}

/// The system font used to draw the display, loaded once.
fn font() -> Option<&'static FontArc> {
    static FONT: OnceLock<Option<FontArc>> = OnceLock::new();
    FONT.get_or_init(|| {
        // The same font egui draws the interface with.
        let defs = eframe::egui::FontDefinitions::default();
        let data = defs
            .font_data
            .get("Ubuntu-Light")
            .or_else(|| defs.font_data.values().next())?;
        FontArc::try_from_vec((*data.font).as_ref().to_vec()).ok()
    })
    .as_ref()
}

/// The outline of a rectangle with rounded corners.
fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = 0.5523 * r;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish()
}

/// A solid paint of the given colour and opacity.
fn paint(c: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(
        c[0],
        c[1],
        c[2],
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    ));
    p.anti_alias = true;
    p
}

/// `text` without the characters this display's one font can't draw (emoji, for the most part), so
/// they are left out rather than shown as empty boxes. Text with nothing drawable is left as it is.
fn drawable(font: &FontArc, text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| c.is_whitespace() || font.glyph_id(*c).0 != 0)
        .collect();
    let kept = kept.trim();
    if kept.is_empty() { text } else { kept }.to_string()
}

/// Width of `text` at `px` pixels.
fn text_width(font: &FontArc, text: &str, px: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px));
    text.chars()
        .map(|c| scaled.h_advance(font.glyph_id(c)))
        .sum()
}

/// Cut `text` with "..." so it fits `max_w`.
fn fit(font: &FontArc, text: &str, px: f32, max_w: f32) -> String {
    if text_width(font, text, px) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    for c in text.chars() {
        let candidate = format!("{out}{c}...");
        if text_width(font, &candidate, px) > max_w {
            break;
        }
        out.push(c);
    }
    format!("{}...", out.trim_end())
}

#[allow(clippy::too_many_arguments)]
/// Draw text with its baseline at `y`, starting at `x`. `weight` > 0 thickens it a little.
fn draw_text(
    pm: &mut Pixmap,
    font: &FontArc,
    text: &str,
    x: f32,
    y: f32,
    px: f32,
    color: [u8; 3],
    weight: f32,
) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let offsets: &[f32] = if weight > 0.0 { &[0.0, weight] } else { &[0.0] };
    for &dx in offsets {
        let scaled = font.as_scaled(PxScale::from(px));
        let mut cursor = x + dx;
        for c in text.chars() {
            let id = font.glyph_id(c);
            let glyph = id.with_scale_and_position(PxScale::from(px), point(cursor, y));
            cursor += scaled.h_advance(id);
            let Some(outlined) = font.outline_glyph(glyph) else {
                continue;
            };
            let b = outlined.px_bounds();
            let data = pm.data_mut();
            outlined.draw(|gx, gy, cov| {
                let (px_x, px_y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px_x < 0 || px_y < 0 || px_x >= w || px_y >= h || cov <= 0.0 {
                    return;
                }
                let i = ((px_y * w + px_x) * 4) as usize;
                // Source over, premultiplied.
                let inv = 1.0 - cov;
                for (k, ch) in color.iter().enumerate() {
                    let src = f32::from(*ch) * cov;
                    data[i + k] = (src + f32::from(data[i + k]) * inv).min(255.0) as u8;
                }
                data[i + 3] = (255.0 * cov + f32::from(data[i + 3]) * inv).min(255.0) as u8;
            });
        }
    }
}

/// Draw the bar at `scale` (1.0 = 96 dpi).
pub fn render(view: &View<'_>, look: &Look, scale: f32) -> Image {
    let s = scale.clamp(0.5, 4.0);
    let (w, h) = ((WIDTH * s).round() as u32, (HEIGHT * s).round() as u32);
    let mut pm = Pixmap::new(w, h).expect("non-zero size");
    let id = Transform::identity();

    // Card and a hairline edge in the accent colour.
    if let Some(card) = rounded_rect(0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0, 14.0 * s) {
        pm.fill_path(
            &card,
            &paint(look.background, 1.0),
            FillRule::Winding,
            id,
            None,
        );
        let stroke = Stroke {
            width: 1.2 * s,
            ..Stroke::default()
        };
        pm.stroke_path(&card, &paint(look.accent, 0.55), &stroke, id, None);
    }

    let fg = look.foreground;
    let volume = view.volume.clamp(0.0, 1.0);

    // A bulb for a light; otherwise a speaker, crossed out while muted.
    let (ix, iy) = (20.0 * s, 22.0 * s);
    if view.light {
        // Lit in the accent colour when on; a dim outline when off.
        let c = (ix + 11.0 * s, iy + 7.0 * s);
        let mut glass = PathBuilder::new();
        glass.push_circle(c.0, c.1, 7.5 * s);
        let mut base = PathBuilder::new();
        base.move_to(c.0 - 3.5 * s, iy + 16.0 * s);
        base.line_to(c.0 + 3.5 * s, iy + 16.0 * s);
        base.move_to(c.0 - 2.5 * s, iy + 19.5 * s);
        base.line_to(c.0 + 2.5 * s, iy + 19.5 * s);
        let stroke = Stroke {
            width: 2.0 * s,
            ..Stroke::default()
        };
        if let Some(p) = glass.finish() {
            if view.muted {
                pm.stroke_path(&p, &paint(fg, 0.5), &stroke, id, None);
            } else {
                pm.fill_path(&p, &paint(look.accent, 1.0), FillRule::Winding, id, None);
            }
        }
        if let Some(p) = base.finish() {
            let alpha = if view.muted { 0.5 } else { 1.0 };
            pm.stroke_path(&p, &paint(fg, alpha), &stroke, id, None);
        }
    } else {
        let mut sp = PathBuilder::new();
        sp.move_to(ix, iy + 5.0 * s);
        sp.line_to(ix + 5.0 * s, iy + 5.0 * s);
        sp.line_to(ix + 11.0 * s, iy);
        sp.line_to(ix + 11.0 * s, iy + 18.0 * s);
        sp.line_to(ix + 5.0 * s, iy + 13.0 * s);
        sp.line_to(ix, iy + 13.0 * s);
        sp.close();
        if let Some(p) = sp.finish() {
            pm.fill_path(
                &p,
                &paint(fg, if view.muted { 0.5 } else { 1.0 }),
                FillRule::Winding,
                id,
                None,
            );
        }
        if view.muted {
            let mut x = PathBuilder::new();
            x.move_to(ix + 14.0 * s, iy + 4.0 * s);
            x.line_to(ix + 24.0 * s, iy + 14.0 * s);
            x.move_to(ix + 24.0 * s, iy + 4.0 * s);
            x.line_to(ix + 14.0 * s, iy + 14.0 * s);
            if let Some(p) = x.finish() {
                let stroke = Stroke {
                    width: 2.2 * s,
                    ..Stroke::default()
                };
                pm.stroke_path(&p, &paint(look.accent, 1.0), &stroke, id, None);
            }
        } else {
            // Sound waves: more of them the louder it is.
            let waves = if volume > 0.66 {
                2
            } else if volume > 0.05 {
                1
            } else {
                0
            };
            for n in 0..waves {
                let r = (7.0 + 5.0 * n as f32) * s;
                let c = (ix + 13.0 * s, iy + 9.0 * s);
                let mut a = PathBuilder::new();
                a.move_to(c.0 + r * 0.5, c.1 - r * 0.8);
                a.quad_to(c.0 + r * 1.15, c.1, c.0 + r * 0.5, c.1 + r * 0.8);
                if let Some(p) = a.finish() {
                    let stroke = Stroke {
                        width: 1.8 * s,
                        ..Stroke::default()
                    };
                    pm.stroke_path(&p, &paint(fg, 0.9), &stroke, id, None);
                }
            }
        }
    }

    // Name on the left, level (or MUTED) on the right.
    if let Some(font) = font() {
        let right = w as f32 - 20.0 * s;
        let readout = if view.muted {
            if view.light { "OFF" } else { "MUTED" }.to_string()
        } else {
            format!("{:.0}%", volume * 100.0)
        };
        let rpx = 22.0 * s;
        let rw = text_width(font, &readout, rpx);
        draw_text(
            &mut pm,
            font,
            &readout,
            right - rw,
            38.0 * s,
            rpx,
            if view.muted { look.accent } else { fg },
            0.5 * s,
        );
        let name_x = 56.0 * s;
        let npx = 17.0 * s;
        let name = fit(
            font,
            &drawable(font, view.name),
            npx,
            right - rw - 14.0 * s - name_x,
        );
        draw_text(&mut pm, font, &name, name_x, 37.0 * s, npx, fg, 0.3 * s);
    }

    // The level bar with a handle.
    let (bx, bw, by, bh) = (20.0 * s, w as f32 - 40.0 * s, 56.0 * s, 8.0 * s);
    if let Some(track) = rounded_rect(bx, by, bw, bh, bh / 2.0) {
        pm.fill_path(&track, &paint(fg, 0.16), FillRule::Winding, id, None);
    }
    let fill_w = (bw * volume).max(0.0);
    if fill_w > 0.5
        && let Some(fill) = rounded_rect(bx, by, fill_w.max(bh), bh, bh / 2.0)
    {
        let color = if view.muted { fg } else { look.accent };
        pm.fill_path(
            &fill,
            &paint(color, if view.muted { 0.3 } else { 1.0 }),
            FillRule::Winding,
            id,
            None,
        );
    }
    let mut knob = PathBuilder::new();
    knob.push_circle(bx + fill_w.max(bh / 2.0), by + bh / 2.0, 7.0 * s);
    if let Some(p) = knob.finish() {
        pm.fill_path(
            &p,
            &paint(fg, if view.muted { 0.6 } else { 1.0 }),
            FillRule::Winding,
            id,
            None,
        );
    }
    let _ = Rect::from_xywh(0.0, 0.0, 1.0, 1.0);

    Image {
        width: w,
        height: h,
        rgba: pm.take(),
    }
}

// ---------- the window ----------

/// The Windows side: a click-through window that stays on top of other programs.
#[cfg(windows)]
mod win {
    use super::{Image, MonitorRect};
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        EnumDisplayMonitors, GetDC, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, ReleaseDC,
        SelectObject,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, RegisterClassW, SW_HIDE,
        SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos,
        ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::{BOOL, PCWSTR, w};

    pub struct Window {
        hwnd: HWND,
    }

    unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: forwards the unchanged arguments of a window message.
        unsafe { DefWindowProcW(h, m, wp, lp) }
    }

    /// Register the window class, once.
    fn class() -> Option<PCWSTR> {
        static OK: OnceLock<bool> = OnceLock::new();
        let ok = *OK.get_or_init(|| {
            // SAFETY: registers a plain window class with a valid procedure.
            unsafe {
                let Ok(hi) = GetModuleHandleW(None) else {
                    return false;
                };
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: hi.into(),
                    lpszClassName: w!("MixerCraftOsd"),
                    ..Default::default()
                };
                RegisterClassW(&wc) != 0
            }
        });
        ok.then(|| w!("MixerCraftOsd"))
    }

    impl Window {
        pub fn new() -> Option<Self> {
            let class = class()?;
            // SAFETY: creates an owned, click-through, never-activated popup window.
            unsafe {
                let hi = GetModuleHandleW(None).ok()?;
                let hwnd = CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TOPMOST
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT,
                    class,
                    w!("MixerCraft OSD"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    Some(hi.into()),
                    None,
                )
                .ok()?;
                Some(Self { hwnd })
            }
        }

        /// Show `img` with its top-left corner at (x, y), fading with `opacity` (0..=1).
        pub fn show(&self, img: &Image, x: i32, y: i32, opacity: f32) {
            // SAFETY: standard layered-window update with a DIB section that lives for the call.
            unsafe {
                let screen = GetDC(None);
                let mem = CreateCompatibleDC(Some(screen));
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: img.width as i32,
                        biHeight: -(img.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                if let Ok(bmp) =
                    CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                    && !bits.is_null()
                {
                    let dst = std::slice::from_raw_parts_mut(bits.cast::<u8>(), img.rgba.len());
                    for (d, s) in dst.chunks_exact_mut(4).zip(img.rgba.chunks_exact(4)) {
                        // RGBA -> BGRA, already premultiplied.
                        d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
                    }
                    let old = SelectObject(mem, bmp.into());
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0) as u8,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let pos = POINT { x, y };
                    let size = SIZE {
                        cx: img.width as i32,
                        cy: img.height as i32,
                    };
                    let src = POINT { x: 0, y: 0 };
                    let _ = UpdateLayeredWindow(
                        self.hwnd,
                        Some(screen),
                        Some(&pos),
                        Some(&size),
                        Some(mem),
                        Some(&src),
                        COLORREF(0),
                        Some(&blend),
                        ULW_ALPHA,
                    );
                    SelectObject(mem, old);
                    let _ = DeleteObject(bmp.into());
                }
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        pub fn hide(&self) {
            // SAFETY: hides a window this struct owns.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: destroys the window created in `new`.
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the address of the Vec passed to EnumDisplayMonitors below.
        let out = unsafe { &mut *(data.0 as *mut Vec<MonitorRect>) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is correctly sized and `m` came from the enumeration.
        if unsafe { GetMonitorInfoW(m, &mut info) }.as_bool() {
            let (mut dx, mut dy) = (96_u32, 96_u32);
            // SAFETY: plain query on a valid monitor.
            let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
            let r = info.rcMonitor;
            out.push(MonitorRect {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                scale: dx.max(48) as f32 / 96.0,
                primary: info.dwFlags & 1 != 0,
            });
        }
        BOOL(1)
    }

    /// The position and size of each screen.
    pub fn monitors() -> Vec<MonitorRect> {
        let mut out: Vec<MonitorRect> = Vec::new();
        // SAFETY: the callback only runs during this call and `out` outlives it.
        unsafe {
            let _ =
                EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize));
        }
        out.sort_by_key(|m| (!m.primary, m.x, m.y));
        out
    }
}

#[cfg(windows)]
pub use win::{Window, monitors};

/// Every monitor, the main one first.
#[cfg(not(windows))]
pub fn monitors() -> Vec<MonitorRect> {
    vec![MonitorRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.0,
        primary: true,
    }]
}

/// Stand-in: the on-screen display exists only on Windows.
#[cfg(not(windows))]
pub struct Window;

#[cfg(not(windows))]
impl Window {
    /// Create the stand-in window.
    pub fn new() -> Option<Self> {
        Some(Self)
    }
    /// Does nothing here.
    pub fn show(&self, _img: &Image, _x: i32, _y: i32, _opacity: f32) {}
    /// Does nothing here.
    pub fn hide(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        Look::from_settings("#202226", "#f2f2f2", "#ff8800")
    }

    #[test]
    fn the_display_leaves_out_characters_it_cannot_draw() {
        let font = font().expect("egui's own font");
        assert_eq!(drawable(font, "\u{1F3AE} Games"), "Games");
        assert_eq!(drawable(font, "Chrome"), "Chrome");
    }

    #[test]
    fn colours_parse_and_fall_back() {
        assert_eq!(parse_hex("#ff8800"), Some([255, 136, 0]));
        assert_eq!(parse_hex("ff8800"), Some([255, 136, 0]));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(to_hex([1, 2, 3]), "#010203");
        let l = Look::from_settings("nonsense", "", "#000000");
        assert_eq!(l.background, [0x20, 0x22, 0x26]);
        assert_eq!(l.accent, [0, 0, 0]);
    }

    #[test]
    fn it_sits_where_it_is_told() {
        let m = MonitorRect {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
            scale: 1.0,
            primary: false,
        };
        let size = (330, 84);
        assert_eq!(place(&m, size, "top-left", 50), (1970, 50));
        assert_eq!(
            place(&m, size, "top-right", 50),
            (1920 + 2560 - 330 - 50, 50)
        );
        assert_eq!(
            place(&m, size, "bottom-center", 50),
            (1920 + (2560 - 330) / 2, 1440 - 84 - 50)
        );
        assert_eq!(
            place(&m, size, "center", 0),
            (1920 + (2560 - 330) / 2, (1440 - 84) / 2)
        );
        // Unknown names fall back to the default.
        assert_eq!(
            place(&m, size, "???", 50),
            place(&m, size, "bottom-center", 50)
        );
    }

    #[test]
    fn it_draws_something_visible_at_every_scale_and_state() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for (v, muted) in [(0.0, false), (0.5, false), (1.0, false), (0.7, true)] {
                let img = render(
                    &View {
                        name: "A rather long application name that has to be cut short somewhere",
                        volume: v,
                        muted,
                        light: false,
                    },
                    &look(),
                    scale,
                );
                assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
                assert!(img.width as f32 >= WIDTH * scale - 1.0);
                // The card is opaque in the middle and see-through in the rounded corners.
                let at = |x: u32, y: u32| img.rgba[((y * img.width + x) * 4 + 3) as usize];
                assert_eq!(at(img.width / 2, 2), 255);
                assert_eq!(at(0, 0), 0);
                // Premultiplied data never has a colour channel above alpha.
                assert!(
                    img.rgba
                        .chunks_exact(4)
                        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
                );
            }
        }
    }

    /// `MC_OSD_DUMP=<dir> cargo test dump_images` writes raw RGBA files for a visual check.
    #[test]
    fn dump_images() {
        let Ok(dir) = std::env::var("MC_OSD_DUMP") else {
            return;
        };
        for (n, v, m) in [("a", 0.62, false), ("b", 0.0, true), ("c", 1.0, false)] {
            let img = render(
                &View {
                    name: "Spotify",
                    volume: v,
                    muted: m,
                    light: false,
                },
                &look(),
                2.0,
            );
            let mut bytes = format!("{} {}\n", img.width, img.height).into_bytes();
            bytes.extend_from_slice(&img.rgba);
            std::fs::write(format!("{dir}/{n}.rgba"), bytes).unwrap();
        }
    }

    #[test]
    fn the_bar_follows_the_level() {
        let lit = |v: f32| {
            let img = render(
                &View {
                    name: "x",
                    volume: v,
                    muted: false,
                    light: false,
                },
                &look(),
                1.0,
            );
            // Count accent-coloured pixels on the bar's row.
            let y = 60;
            (0..img.width)
                .filter(|x| {
                    let i = ((y * img.width + x) * 4) as usize;
                    img.rgba[i] > 200 && img.rgba[i + 2] < 60
                })
                .count()
        };
        assert!(lit(0.1) < lit(0.5));
        assert!(lit(0.5) < lit(0.95));
    }
}
