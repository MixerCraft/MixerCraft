//! Application icons for the target picker: the real icon of each executable (as MIDI Mixer shows),
//! cached as egui textures, with painted glyphs for devices and for apps whose icon can't be read.
//!
//! Extraction is Windows-only and defensive: at most a couple of icons per frame, every failure falls
//! back to a glyph, and `MIXERCRAFT_NO_ICONS=1` (or safe mode) turns it off entirely.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2};
use std::collections::HashMap;

/// What a picker row is about; picks the fallback glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    Focus,
    Master,
    App,
    Output,
    Input,
    /// Media and system keys.
    Media,
    /// A key combination.
    Keys,
    /// Run a file or program.
    Run,
    /// Switch to the next device.
    Cycle,
    /// A soundboard sound.
    Sound,
    /// Record from a microphone.
    Record,
    /// A monitor's brightness.
    Monitor,
    /// A pause.
    Clock,
    /// Another program's window.
    Window,
}

/// What to draw: the glyph kind, the name (for the letter fallback) and the executable (for the real icon).
#[derive(Clone, Copy)]
pub struct IconSpec<'a> {
    pub kind: IconKind,
    pub label: &'a str,
    pub exe_path: Option<&'a str>,
}

/// Program icons already loaded, so each is read from disk only once.
#[derive(Default)]
pub struct IconCache {
    textures: HashMap<String, Option<TextureHandle>>,
    loaded_this_frame: u8,
}

impl IconCache {
    /// Call once per frame.
    pub fn new_frame(&mut self) {
        self.loaded_this_frame = 0;
    }

    /// Whether reading program icons is switched off.
    fn disabled() -> bool {
        crate::diag::safe_mode()
            || std::env::var("MIXERCRAFT_NO_ICONS").is_ok_and(|v| !v.is_empty() && v != "0")
    }

    /// The icon of an executable, loading it on first use (at most two per frame).
    pub fn get(&mut self, ctx: &egui::Context, exe_path: &str) -> Option<&TextureHandle> {
        if !self.textures.contains_key(exe_path) {
            if self.loaded_this_frame >= 2 || Self::disabled() {
                return None;
            }
            self.loaded_this_frame += 1;
            let tex = extract(exe_path).map(|img| {
                ctx.load_texture(
                    format!("icon:{exe_path}"),
                    img,
                    egui::TextureOptions::LINEAR,
                )
            });
            self.textures.insert(exe_path.to_string(), tex);
        }
        self.textures.get(exe_path).and_then(|t| t.as_ref())
    }

    /// Paint an icon (or its glyph) into `rect`.
    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        spec: IconSpec<'_>,
        tint: Color32,
        accent: Color32,
    ) {
        if let Some(tex) = spec.exe_path.and_then(|p| self.get(ui.ctx(), p)) {
            let alpha = if tint.a() < 255 { 120 } else { 255 };
            ui.painter().image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::from_white_alpha(alpha),
            );
            return;
        }
        glyph(ui.painter(), rect, spec.kind, spec.label, tint, accent);
    }
}

/// Simple vector glyphs, so every row has an icon even without the real one.
fn glyph(
    p: &egui::Painter,
    rect: Rect,
    kind: IconKind,
    label: &str,
    color: Color32,
    accent: Color32,
) {
    let c = rect.center();
    let u = rect.width() / 24.0;
    let stroke = Stroke::new(1.6 * u.max(0.6), color);
    match kind {
        IconKind::Output | IconKind::Master => {
            // Speaker cone and two sound arcs.
            let pts = vec![
                c + Vec2::new(-8.0, -3.0) * u,
                c + Vec2::new(-4.0, -3.0) * u,
                c + Vec2::new(1.0, -8.0) * u,
                c + Vec2::new(1.0, 8.0) * u,
                c + Vec2::new(-4.0, 3.0) * u,
                c + Vec2::new(-8.0, 3.0) * u,
            ];
            p.add(Shape::convex_polygon(
                pts,
                if kind == IconKind::Master {
                    accent
                } else {
                    color
                },
                Stroke::NONE,
            ));
            for r in [5.0, 9.0] {
                let arc: Vec<Pos2> = (-4..=4)
                    .map(|i| {
                        let a = i as f32 * 0.22;
                        c + Vec2::new(2.0 + r * a.cos() * 0.8, r * a.sin()) * u
                    })
                    .collect();
                p.add(Shape::line(arc, stroke));
            }
        }
        IconKind::Input => {
            // Microphone: capsule, cradle and stand.
            p.rect_filled(
                Rect::from_center_size(c + Vec2::new(0.0, -3.0) * u, Vec2::new(7.0, 12.0) * u),
                3.5 * u,
                color,
            );
            let cradle: Vec<Pos2> = (0..=8)
                .map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 8.0;
                    c + Vec2::new(-6.5 * a.cos(), 2.0 + 6.5 * a.sin()) * u
                })
                .collect();
            p.add(Shape::line(cradle, stroke));
            p.line_segment(
                [c + Vec2::new(0.0, 8.5) * u, c + Vec2::new(0.0, 11.0) * u],
                stroke,
            );
        }
        IconKind::Media => {
            // A play triangle with a bar: transport controls.
            let tri = vec![
                c + Vec2::new(-5.0, -8.0) * u,
                c + Vec2::new(7.0, 0.0) * u,
                c + Vec2::new(-5.0, 8.0) * u,
            ];
            p.add(Shape::convex_polygon(tri, accent, Stroke::NONE));
            p.rect_filled(
                Rect::from_center_size(c + Vec2::new(-8.5, 0.0) * u, Vec2::new(2.5, 16.0) * u),
                1.0,
                accent,
            );
        }
        IconKind::Keys => {
            // A keyboard key: rounded square with a legend.
            p.rect_stroke(
                Rect::from_center_size(c, Vec2::new(19.0, 16.0) * u),
                3.5 * u,
                stroke,
                egui::StrokeKind::Inside,
            );
            for dx in [-5.0, 0.0, 5.0] {
                p.circle_filled(c + Vec2::new(dx, -2.0) * u, 1.3 * u, color);
            }
            p.line_segment(
                [c + Vec2::new(-5.0, 4.0) * u, c + Vec2::new(5.0, 4.0) * u],
                stroke,
            );
        }
        IconKind::Run => {
            // A window with a right arrow.
            p.rect_stroke(
                Rect::from_center_size(c, Vec2::new(20.0, 16.0) * u),
                2.5 * u,
                stroke,
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [c + Vec2::new(-5.0, 0.0) * u, c + Vec2::new(5.0, 0.0) * u],
                stroke,
            );
            p.add(Shape::line(
                vec![
                    c + Vec2::new(1.5, -3.5) * u,
                    c + Vec2::new(5.0, 0.0) * u,
                    c + Vec2::new(1.5, 3.5) * u,
                ],
                stroke,
            ));
        }
        IconKind::Monitor => {
            // A screen on a stand.
            let screen =
                Rect::from_center_size(c + Vec2::new(0.0, -2.0) * u, Vec2::new(17.0, 12.0) * u);
            p.rect_stroke(screen, 2.0 * u, stroke, egui::StrokeKind::Middle);
            p.line_segment(
                [c + Vec2::new(0.0, 4.0) * u, c + Vec2::new(0.0, 7.5) * u],
                stroke,
            );
            p.line_segment(
                [c + Vec2::new(-5.0, 8.0) * u, c + Vec2::new(5.0, 8.0) * u],
                stroke,
            );
            p.circle_filled(screen.center(), 2.5 * u, accent);
        }
        IconKind::Clock => {
            p.circle_stroke(c, 8.5 * u, stroke);
            p.line_segment([c, c + Vec2::new(0.0, -5.5) * u], stroke);
            p.line_segment([c, c + Vec2::new(4.0, 2.0) * u], stroke);
        }
        IconKind::Window => {
            let frame = Rect::from_center_size(c, Vec2::new(17.0, 14.0) * u);
            p.rect_stroke(frame, 2.0 * u, stroke, egui::StrokeKind::Middle);
            let bar = frame.top() + 4.0 * u;
            p.line_segment(
                [Pos2::new(frame.left(), bar), Pos2::new(frame.right(), bar)],
                stroke,
            );
        }
        IconKind::Cycle => {
            // Two chasing arrows.
            for flip in [1.0_f32, -1.0] {
                let arc: Vec<Pos2> = (0..=6)
                    .map(|i| {
                        let a = std::f32::consts::PI * (0.15 + 0.7 * i as f32 / 6.0);
                        c + Vec2::new(flip * 8.0 * a.cos(), -flip * 8.0 * a.sin()) * u
                    })
                    .collect();
                let tip = *arc.last().expect("arc has points");
                p.add(Shape::line(arc, stroke));
                p.add(Shape::line(
                    vec![
                        tip + Vec2::new(-3.0, -2.0 * flip) * u,
                        tip,
                        tip + Vec2::new(1.0, 3.5 * flip) * u,
                    ],
                    stroke,
                ));
            }
        }
        IconKind::Sound => {
            // A speaker with sound waves.
            let body = vec![
                c + Vec2::new(-8.0, -3.0) * u,
                c + Vec2::new(-4.0, -3.0) * u,
                c + Vec2::new(1.0, -8.0) * u,
                c + Vec2::new(1.0, 8.0) * u,
                c + Vec2::new(-4.0, 3.0) * u,
                c + Vec2::new(-8.0, 3.0) * u,
            ];
            p.add(Shape::convex_polygon(body, accent, Stroke::NONE));
            for r in [4.5_f32, 8.0] {
                let arc: Vec<Pos2> = (0..=6)
                    .map(|i| {
                        let a = -0.9 + 1.8 * i as f32 / 6.0;
                        c + Vec2::new(3.0 + r * a.cos() * 0.8, r * a.sin()) * u
                    })
                    .collect();
                p.add(Shape::line(arc, stroke));
            }
        }
        IconKind::Record => {
            // A red record dot in a ring.
            p.circle_stroke(c, 9.0 * u, stroke);
            p.circle_filled(c, 5.0 * u, Color32::from_rgb(240, 80, 70));
        }
        IconKind::Focus => {
            // A target: the app under focus.
            p.circle_stroke(c, 8.0 * u, Stroke::new(1.6 * u.max(0.6), accent));
            p.circle_filled(c, 3.0 * u, accent);
            for d in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                p.line_segment(
                    [c + d * 8.0 * u, c + d * 11.0 * u],
                    Stroke::new(1.6 * u.max(0.6), accent),
                );
            }
        }
        IconKind::App => {
            p.rect_filled(rect.shrink(2.0 * u), 5.0 * u, color.gamma_multiply(0.35));
            let letter = label
                .chars()
                .find(|c| c.is_alphanumeric())
                .map_or('?', |c| c.to_ascii_uppercase());
            p.text(
                c,
                egui::Align2::CENTER_CENTER,
                letter,
                egui::FontId::proportional(13.0 * u.max(0.8)),
                color,
            );
        }
    }
}

/// Program icons are only read on Windows.
#[cfg(not(windows))]
fn extract(_exe_path: &str) -> Option<egui::ColorImage> {
    None
}

/// Reads an executable's icon through the shell and converts it to RGBA.
#[cfg(windows)]
fn extract(exe_path: &str) -> Option<egui::ColorImage> {
    use core::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, HBITMAP,
    };
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
    use windows::core::PCWSTR;

    // SAFETY: every handle is released on every path; the pixel buffer is sized from the bitmap's
    // own dimensions, which are range-checked first.
    unsafe {
        let wide: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info = SHFILEINFOW::default();
        let got = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if got == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let hicon = info.hIcon;
        let mut icon = ICONINFO::default();
        let mut image = None;
        if GetIconInfo(hicon, &mut icon).is_ok() {
            let color: HBITMAP = icon.hbmColor;
            if !color.is_invalid() {
                let mut bmp = BITMAP::default();
                let wrote = GetObjectW(
                    color.into(),
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bmp as *mut BITMAP as *mut c_void),
                );
                let (w, h) = (bmp.bmWidth, bmp.bmHeight);
                if wrote != 0 && (1..=256).contains(&w) && (1..=256).contains(&h) {
                    let hdc = CreateCompatibleDC(None);
                    let mut bi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: w,
                            biHeight: -h,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    let mut px = vec![0u8; (w * h * 4) as usize];
                    let lines = GetDIBits(
                        hdc,
                        color,
                        0,
                        h as u32,
                        Some(px.as_mut_ptr() as *mut c_void),
                        &mut bi,
                        DIB_RGB_COLORS,
                    );
                    let _ = DeleteDC(hdc);
                    if lines != 0 {
                        let (pixels, _) = px.as_chunks_mut::<4>();
                        for p in pixels.iter_mut() {
                            p.swap(0, 2); // BGRA -> RGBA
                        }
                        // Old icons carry no alpha channel: treat them as opaque.
                        if pixels.iter().all(|p| p[3] == 0) {
                            pixels.iter_mut().for_each(|p| p[3] = 255);
                        }
                        image = Some(egui::ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            &px,
                        ));
                    }
                }
            }
            if !icon.hbmColor.is_invalid() {
                let _ = DeleteObject(icon.hbmColor.into());
            }
            if !icon.hbmMask.is_invalid() {
                let _ = DeleteObject(icon.hbmMask.into());
            }
        }
        let _ = DestroyIcon(hicon);
        image
    }
}
