//! Tiles extracted frames into contact sheets, each cell labelled with its
//! frame number and timestamp so ChatGPT can cite evidence.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{Rgb, RgbImage};

use crate::error::{IoContext, Result};
use crate::font::{draw_text, text_width, GLYPH_H};

#[derive(Clone, Debug)]
pub struct SheetConfig {
    pub cols: u32,
    pub rows: u32,
    /// Longer side of one cell in pixels.
    pub cell_long_side: u32,
}

impl Default for SheetConfig {
    fn default() -> Self {
        Self {
            cols: 3,
            rows: 3,
            cell_long_side: 640,
        }
    }
}

pub struct SheetCell {
    pub image_path: PathBuf,
    pub label: String,
}

const GAP: u32 = 6;
const LABEL_SCALE: u32 = 3;
const LABEL_PAD: u32 = 6;
/// Height of the label strip above every frame. Labels never cover the
/// picture: corners often hold what matters (status bar, logo, price).
const LABEL_H: u32 = GLYPH_H * LABEL_SCALE + 2 * LABEL_PAD;
const BACKGROUND: Rgb<u8> = Rgb([28, 28, 28]);

/// Largest text scale (up to `LABEL_SCALE`) whose label fits in `width`.
fn label_scale(label: &str, width: u32) -> u32 {
    (1..=LABEL_SCALE)
        .rev()
        .find(|&s| text_width(label, s) + 2 * LABEL_PAD <= width)
        .unwrap_or(1)
}

/// Writes `contact_001.jpg`, `contact_002.jpg`, ... into `out_dir` and returns
/// their file names. `aspect` is display width / height of the source video.
pub fn build_sheets(
    cells: &[SheetCell],
    aspect: f64,
    cfg: &SheetConfig,
    out_dir: &Path,
) -> Result<Vec<String>> {
    let (cell_w, cell_h) = cell_size(aspect, cfg.cell_long_side);
    let per_sheet = (cfg.cols * cfg.rows).max(1) as usize;
    let mut names = Vec::new();

    for (sheet_idx, chunk) in cells.chunks(per_sheet).enumerate() {
        let rows = (chunk.len() as u32).div_ceil(cfg.cols);
        let width = cfg.cols * cell_w + (cfg.cols + 1) * GAP;
        let height = rows * (LABEL_H + cell_h) + (rows + 1) * GAP;
        let mut canvas = RgbImage::from_pixel(width, height, BACKGROUND);

        for (i, cell) in chunk.iter().enumerate() {
            let col = i as u32 % cfg.cols;
            let row = i as u32 / cfg.cols;
            let x0 = GAP + col * (cell_w + GAP);
            let y0 = GAP + row * (LABEL_H + cell_h + GAP);

            fill_rect(&mut canvas, x0, y0, cell_w, LABEL_H, Rgb([0, 0, 0]));
            let scale = label_scale(&cell.label, cell_w);
            draw_text(
                &mut canvas,
                x0 + LABEL_PAD,
                y0 + (LABEL_H - GLYPH_H * scale) / 2,
                &cell.label,
                scale,
                Rgb([255, 235, 59]),
            );

            let frame = image::open(&cell.image_path)?
                .resize(cell_w, cell_h, FilterType::Triangle)
                .to_rgb8();
            let ox = x0 + (cell_w - frame.width()) / 2;
            let oy = y0 + LABEL_H + (cell_h - frame.height()) / 2;
            image::imageops::replace(&mut canvas, &frame, ox as i64, oy as i64);
        }

        let name = format!("contact_{:03}.jpg", sheet_idx + 1);
        let path = out_dir.join(&name);
        let file = File::create(&path).at(&path)?;
        let mut writer = BufWriter::new(file);
        JpegEncoder::new_with_quality(&mut writer, 88).encode_image(&canvas)?;
        names.push(name);
    }
    Ok(names)
}

fn cell_size(aspect: f64, long_side: u32) -> (u32, u32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        1.0
    };
    if aspect >= 1.0 {
        (
            long_side,
            ((long_side as f64 / aspect).round() as u32).max(1),
        )
    } else {
        (
            ((long_side as f64 * aspect).round() as u32).max(1),
            long_side,
        )
    }
}

fn fill_rect(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, color: Rgb<u8>) {
    for py in y..(y + h).min(img.height()) {
        for px in x..(x + w).min(img.width()) {
            img.put_pixel(px, py, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_sizes() {
        assert_eq!(cell_size(9.0 / 16.0, 640), (360, 640));
        assert_eq!(cell_size(16.0 / 9.0, 640), (640, 360));
        assert_eq!(cell_size(f64::NAN, 640), (640, 640));
    }

    #[test]
    fn builds_two_sheets() {
        let dir = crate::testutil::TempDir::new();
        let mut cells = Vec::new();
        for i in 0..10u8 {
            let p = dir.path().join(format!("f{i}.png"));
            RgbImage::from_pixel(90, 160, Rgb([i * 20, 100, 200]))
                .save(&p)
                .unwrap();
            cells.push(SheetCell {
                image_path: p,
                label: format!("#{:02} 00:0{}.00", i + 1, i),
            });
        }
        let cfg = SheetConfig {
            cols: 3,
            rows: 3,
            cell_long_side: 320,
        };
        let names = build_sheets(&cells, 9.0 / 16.0, &cfg, dir.path()).unwrap();
        assert_eq!(names, vec!["contact_001.jpg", "contact_002.jpg"]);
        let first = image::open(dir.path().join(&names[0])).unwrap().to_rgb8();
        assert_eq!(first.width(), 3 * 180 + 4 * GAP);
        assert_eq!(first.height(), 3 * (LABEL_H + 320) + 4 * GAP);
        // The label sits above the frame: the frame's top-left pixel is intact.
        let px = first.get_pixel(GAP, GAP + LABEL_H);
        assert!(px[2] > 150 && px[1] > 60, "frame corner covered: {px:?}");
        // The second sheet holds one frame, so it has a single row.
        let second = image::open(dir.path().join(&names[1])).unwrap();
        assert_eq!(second.height(), LABEL_H + 320 + 2 * GAP);
    }

    #[test]
    fn label_shrinks_to_fit_narrow_cells() {
        let label = "#01 00:00.05";
        assert_eq!(label_scale(label, 640), LABEL_SCALE);
        assert!(label_scale(label, 120) < LABEL_SCALE);
        assert_eq!(label_scale(label, 10), 1);
    }
}
