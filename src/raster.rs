//! Page rasterisation via the pure-Rust `hayro` PDF renderer.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};

#[derive(Clone)]
pub struct RenderedPage {
    pub width: usize,
    pub height: usize,
    /// Straight (non-premultiplied) RGBA.
    pub rgba: Vec<u8>,
    /// Page size in points.
    pub point_width: f32,
    pub point_height: f32,
}

pub fn load(bytes: &[u8]) -> Result<Pdf, String> {
    Pdf::new(bytes.to_vec()).map_err(|e| format!("Could not read this PDF: {e:?}"))
}

pub fn page_count(bytes: &[u8]) -> Result<usize, String> {
    let pdf = load(bytes)?;
    Ok(pdf.pages().len())
}

/// Page dimensions in points.
pub fn page_size(bytes: &[u8], index: usize) -> Result<(f32, f32), String> {
    let pdf = load(bytes)?;
    let pages = pdf.pages();
    let page = pages
        .get(index)
        .ok_or_else(|| format!("Page {} does not exist in this PDF.", index + 1))?;
    Ok(page.render_dimensions())
}

/// Render one page at `scale` into an RGBA buffer.
pub fn render_page(bytes: &[u8], index: usize, scale: f32) -> Result<RenderedPage, String> {
    let pdf = load(bytes)?;
    let pages = pdf.pages();
    let page = pages
        .get(index)
        .ok_or_else(|| format!("Page {} does not exist in this PDF.", index + 1))?;

    let (point_width, point_height) = page.render_dimensions();

    let cache = RenderCache::new();
    let interpreter = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale: scale.max(0.05),
        y_scale: scale.max(0.05),
        ..Default::default()
    };

    let pixmap = render(&page, &cache, &interpreter, &render_settings, &pixmap_settings);

    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;

    // vello stores premultiplied RGBA; un-premultiply so the filters see true
    // colour values.
    let mut rgba = Vec::with_capacity(width * height * 4);
    for pixel in pixmap.data() {
        let a = pixel.a;
        if a == 0 {
            rgba.extend_from_slice(&[255, 255, 255, 255]);
        } else if a == 255 {
            rgba.extend_from_slice(&[pixel.r, pixel.g, pixel.b, 255]);
        } else {
            let alpha = a as f32 / 255.0;
            let un = |v: u8| -> u8 { (v as f32 / alpha).round().clamp(0.0, 255.0) as u8 };
            rgba.extend_from_slice(&[un(pixel.r), un(pixel.g), un(pixel.b), a]);
        }
    }

    Ok(RenderedPage {
        width,
        height,
        rgba,
        point_width,
        point_height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_rejected() {
        assert!(page_count(b"not a pdf").is_err());
    }
}
