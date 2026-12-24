//! The MixerCraft logo (`icon/MixerCraft.svg`), pre-rendered to PNG so no SVG engine is needed at run
//! time. The same artwork is embedded in the .exe (see `build.rs`) for Explorer and the taskbar.

/// The logo at 32 pixels, for the tray.
const PNG_32: &[u8] = include_bytes!("../icon/32.png");
/// The logo at 256 pixels, for the window.
const PNG_256: &[u8] = include_bytes!("../icon/256.png");

/// RGBA pixels of the logo; `size` picks the 32 px or the 256 px picture.
pub fn rgba(size: u32) -> (Vec<u8>, u32, u32) {
    let png = if size <= 32 { PNG_32 } else { PNG_256 };
    let pm = tiny_skia::Pixmap::decode_png(png).expect("the bundled icon is a valid PNG");
    let (w, h) = (pm.width(), pm.height());
    (pm.take_demultiplied(), w, h)
}

/// The window / taskbar icon.
pub fn egui_icon() -> eframe::egui::IconData {
    let (rgba, width, height) = rgba(256);
    eframe::egui::IconData {
        rgba,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_sizes_decode() {
        for (size, expect) in [(32, 32), (256, 256)] {
            let (rgba, w, h) = super::rgba(size);
            assert_eq!((w, h), (expect, expect));
            assert_eq!(rgba.len(), (w * h * 4) as usize);
            assert_eq!(rgba[3], 0, "the rounded corners are transparent");
        }
    }
}
