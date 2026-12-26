//! Paralign's mark, drawn in code and written to `assets/icon.ico` for the exe and File Explorer.
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::ExtendedColorType;

const SIZES: [u32; 5] = [16, 32, 48, 64, 256];

/// RGBA pixels of the mark, `n` by `n`.
pub fn pixels(n: u32) -> Vec<u8> {
    // The same two offset sheets as the drawn mark.
    let n = n as usize;
    let mut rgba = vec![0u8; n * n * 4];
    let edge = |v: usize| (v as f64 * n as f64 / 64.0).round() as usize;
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3]| {
        for y in edge(y0)..edge(y1) {
            for x in edge(x0)..edge(x1) {
                rgba[(y * n + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    };
    fill(5, 4, 27, 48, [0, 138, 134]);
    fill(37, 16, 59, 60, [226, 146, 40]);
    fill(16, 28, 48, 36, [36, 52, 64]);
    rgba
}

pub fn app_icon() -> egui::IconData {
    egui::IconData { rgba: pixels(64), width: 64, height: 64 }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// An `.ico` holding the mark at every size File Explorer and the title bar ask for.
pub fn ico() -> Vec<u8> {
    let frames: Vec<IcoFrame> = SIZES
        .iter()
        .map(|&n| IcoFrame::as_png(&pixels(n), n, n, ExtendedColorType::Rgba8).expect("the mark encodes"))
        .collect();
    let mut out = Vec::new();
    IcoEncoder::new(&mut out).encode_images(&frames).expect("the icon file encodes");
    out
}

#[cfg(test)]
fn png(n: u32) -> Vec<u8> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&pixels(n), n, n, ExtendedColorType::Rgba8)
        .expect("the mark encodes");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_as_file(name: &str, made: Vec<u8>) {
        let path = format!("{}/assets/{name}", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("PARALIGN_WRITE_ICON").is_some_and(|v| v == "1") {
            std::fs::create_dir_all(format!("{}/assets", env!("CARGO_MANIFEST_DIR"))).unwrap();
            std::fs::write(&path, made).unwrap();
            return;
        }
        let there = std::fs::read(&path).unwrap_or_default();
        assert!(
            there == made,
            "assets/{name} differs from the drawing in src/icon.rs. Run: PARALIGN_WRITE_ICON=1 cargo test -- icon::"
        );
    }

    #[test]
    fn icon_file_matches_the_drawing() {
        same_as_file("icon.ico", ico());
        same_as_file("icon.png", png(256));
    }

    #[test]
    fn full_size_is_the_original_sheets() {
        let p = pixels(64);
        let at = |x: usize, y: usize| &p[(y * 64 + x) * 4..][..4];
        assert_eq!(at(5, 4), [0, 138, 134, 255]);
        assert_eq!(at(37, 16), [226, 146, 40, 255]);
        assert_eq!(at(16, 28), [36, 52, 64, 255]);
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
    }
}
