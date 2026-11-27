//! Pixel filters for rendered PDF pages.
//!
//! Every algorithm here is a direct port of the reference implementation, so a
//! given input buffer produces the same output buffer.

use crate::settings::Settings;
use std::collections::HashMap;

/// Brightness weightings (Rec. 601-ish, fixed point).
#[inline]
pub fn luma(r: u32, g: u32, b: u32) -> u8 {
    (((r * 77 + g * 150 + b * 29) >> 8) & 0xff) as u8
}

/// Same weighting for already-normalised channel values.
#[inline]
pub fn luma_f(r: f64, g: f64, b: f64) -> u8 {
    let value = (r * 77.0 + g * 150.0 + b * 29.0).trunc();
    if value <= 0.0 {
        return 0;
    }
    let shifted = (value as i64) >> 8;
    shifted.clamp(0, 255) as u8
}

pub fn invert_lut() -> [u8; 256] {
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = 255 - i as u8;
    }
    table
}

/// Ink-saving grayscale curve: near-white becomes pure white.
pub fn gray_curve() -> [u8; 256] {
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = if i > 238 {
            255
        } else {
            (225.0 * (i as f64 / 238.0).powf(1.5)).round() as u8
        };
    }
    table
}

/// Brightening gamma applied before adaptive thresholding.
pub fn pre_threshold() -> [u8; 256] {
    let mut table = [0u8; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        *slot = (255.0 * (i as f64 / 255.0).powf(0.6)).round() as u8;
    }
    table
}

pub const DARK_CELL: u8 = 110;
pub const LIGHT_PIXEL: u8 = 128;
pub const UNKNOWN: u8 = 255;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    pub fn full(width: usize, height: usize) -> Self {
        Self { x: 0, y: 0, w: width, h: height }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DominantColor {
    pub color: [f64; 3],
    pub share: f64,
}

/// Dominant colour inside a rectangle, via a 4-bit-per-channel histogram.
pub fn dominant_color(width: usize, height: usize, data: &[u8], rect: Rect) -> Option<DominantColor> {
    let area = (rect.w * rect.h) as f64;
    if area <= 0.0 || width == 0 || data.len() < width * height * 4 {
        return None;
    }

    let step = ((area / 40_000.0).sqrt().round() as usize).max(1);
    let mut counts = vec![0u32; 4096];
    let mut sums = vec![0f64; 4096 * 3];
    let mut samples: u32 = 0;

    let y_end = (rect.y + rect.h).min(height);
    let x_end = (rect.x + rect.w).min(width);
    let mut y = rect.y;
    while y < y_end {
        let mut x = rect.x;
        while x < x_end {
            let p = (y * width + x) * 4;
            let r = data[p] as u32;
            let g = data[p + 1] as u32;
            let b = data[p + 2] as u32;
            let bin = (((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4)) as usize;
            counts[bin] += 1;
            sums[bin * 3] += r as f64;
            sums[bin * 3 + 1] += g as f64;
            sums[bin * 3 + 2] += b as f64;
            samples += 1;
            x += step;
        }
        y += step;
    }

    if samples == 0 {
        return None;
    }

    let mut best = 0usize;
    for k in 1..4096 {
        if counts[k] > counts[best] {
            best = k;
        }
    }

    let n = counts[best];
    if n == 0 {
        return None;
    }

    Some(DominantColor {
        color: [
            sums[best * 3] / n as f64,
            sums[best * 3 + 1] / n as f64,
            sums[best * 3 + 2] / n as f64,
        ],
        share: n as f64 / samples as f64,
    })
}

/// Dominant colour of a dark background, or `None` if the page is already light.
pub fn detect_background(width: usize, height: usize, data: &[u8], rect: Option<Rect>) -> Option<[f64; 3]> {
    let d = dominant_color(width, height, data, rect.unwrap_or_else(|| Rect::full(width, height)))?;
    if d.share < 0.2 {
        return None;
    }
    if luma_f(d.color[0], d.color[1], d.color[2]) <= DARK_CELL {
        Some(d.color)
    } else {
        None
    }
}

/// Per-channel strength (0..1) for a colour-dodge mapping that whitens the background.
pub fn white_point_strength(bg: [f64; 3]) -> [f64; 3] {
    [
        (bg[0] + 10.0).min(200.0) / 255.0,
        (bg[1] + 10.0).min(200.0) / 255.0,
        (bg[2] + 10.0).min(200.0) / 255.0,
    ]
}

/// Build the 256-entry dodge tables for a strength triple.
pub fn dodge_tables(strength: [f64; 3]) -> [[u8; 256]; 3] {
    let mut out = [[0u8; 256]; 3];
    for (channel, s) in strength.iter().enumerate() {
        let denom = (1.0 - s).max(0.001);
        for v in 0..256usize {
            let mapped = (v as f64 / denom).round();
            out[channel][v] = mapped.clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Depth-first flood fill over cells sharing `start`'s tone.
fn flood_component(dark: &[u8], gw: usize, start: usize, seen: &mut [u8], out: &mut Vec<usize>) {
    let n = dark.len();
    let tone = dark[start];
    let mut stack = vec![start];
    seen[start] = 1;

    while let Some(c) = stack.pop() {
        out.push(c);
        let x = c % gw;
        let neighbours = [
            if x > 0 { c as i32 - 1 } else { -1 },
            if x + 1 < gw { c as i32 + 1 } else { -1 },
            if c >= gw { c as i32 - gw as i32 } else { -1 },
            if c + gw < n { c as i32 + gw as i32 } else { -1 },
        ];
        for nb in neighbours {
            if nb >= 0 {
                let nb = nb as usize;
                if seen[nb] == 0 && dark[nb] == tone {
                    seen[nb] = 1;
                    stack.push(nb);
                }
            }
        }
    }
}

/// Spread known labels into the UNKNOWN cell-border pixels.
fn grow_labels(
    label: &mut [u8],
    width: usize,
    data: &[u8],
    match_tone: bool,
    queue: &mut std::collections::VecDeque<usize>,
) {
    let len = label.len();

    let pixel_luma = |i: usize| -> u8 {
        let p = i * 4;
        luma(data[p] as u32, data[p + 1] as u32, data[p + 2] as u32)
    };
    let accepts = |from_value: u8, i: usize| -> bool {
        if !match_tone {
            return true;
        }
        (from_value == 0) == (pixel_luma(i) >= LIGHT_PIXEL)
    };
    let neighbours = |i: usize| -> [i32; 4] {
        let x = i % width;
        [
            if x > 0 { i as i32 - 1 } else { -1 },
            if x + 1 < width { i as i32 + 1 } else { -1 },
            if i >= width { i as i32 - width as i32 } else { -1 },
            if i + width < len { i as i32 + width as i32 } else { -1 },
        ]
    };

    for i in 0..len {
        if label[i] != UNKNOWN {
            continue;
        }
        for nb in neighbours(i) {
            if nb >= 0 {
                let j = nb as usize;
                let value = label[j];
                if value != UNKNOWN && accepts(value, i) {
                    label[i] = value;
                    queue.push_back(i);
                    break;
                }
            }
        }
    }

    while let Some(i) = queue.pop_front() {
        let value = label[i];
        for nb in neighbours(i) {
            if nb >= 0 {
                let j = nb as usize;
                if label[j] == UNKNOWN && accepts(value, j) {
                    label[j] = value;
                    queue.push_back(j);
                }
            }
        }
    }
}

/// Region segmentation: 0 = keep as-is, k > 0 = invert (k identifies the dark region).
pub fn smart_invert_labels(width: usize, height: usize, data: &[u8]) -> Vec<u8> {
    let cell = ((width as f64 / 160.0).round() as usize).max(6);
    let gw = width.div_ceil(cell);
    let gh = height.div_ceil(cell);
    let n = gw * gh;
    if n == 0 || width == 0 || height == 0 {
        return vec![0; width * height];
    }

    let pixel_luma = |i: usize| -> u8 {
        let p = i * 4;
        luma(data[p] as u32, data[p + 1] as u32, data[p + 2] as u32)
    };

    // 1. Background tone per cell (median of up to 64 samples).
    let mut dark = vec![0u8; n];
    let mut samples = [0u8; 64];
    for gy in 0..gh {
        let y0 = gy * cell;
        let y1 = (y0 + cell).min(height);
        let sy = (((y1 - y0) / 8) as usize).max(1);
        for gx in 0..gw {
            let x0 = gx * cell;
            let x1 = (x0 + cell).min(width);
            let sx = (((x1 - x0) / 8) as usize).max(1);

            let mut count = 0usize;
            let mut y = y0;
            while y < y1 && count < 64 {
                let mut x = x0;
                while x < x1 && count < 64 {
                    samples[count] = pixel_luma(y * width + x);
                    count += 1;
                    x += sx;
                }
                y += sy;
            }

            let median = if count == 0 {
                0
            } else {
                let mut slice: Vec<u8> = samples[..count].to_vec();
                slice.sort_unstable();
                slice[count >> 1]
            };
            dark[gy * gw + gx] = if median < DARK_CELL { 1 } else { 0 };
        }
    }

    // 2. Connected areas; small ones adopt the surrounding tone.
    let min_cells = ((n as f64 * 0.01).round() as usize).max(4);
    let mut seen = vec![0u8; n];
    let mut flips: Vec<Vec<usize>> = Vec::new();
    for c in 0..n {
        if seen[c] != 0 {
            continue;
        }
        let mut cells = Vec::new();
        flood_component(&dark, gw, c, &mut seen, &mut cells);
        if cells.len() < min_cells {
            flips.push(cells);
        }
    }
    for group in flips {
        for c in group {
            dark[c] ^= 1;
        }
    }

    let mut area = vec![0u8; n];
    seen.iter_mut().for_each(|v| *v = 0);
    let mut areas: u16 = 0;
    for c in 0..n {
        if seen[c] != 0 || dark[c] == 0 {
            continue;
        }
        areas += 1;
        let id = areas.min(254) as u8;
        let mut cells = Vec::new();
        flood_component(&dark, gw, c, &mut seen, &mut cells);
        for cell_index in cells {
            area[cell_index] = id;
        }
    }

    // 3. Per-pixel labels, marking cell borders as UNKNOWN.
    let mut label = vec![0u8; width * height];
    let mut unknown: usize = 0;

    for gy in 0..gh {
        for gx in 0..gw {
            let c = gy * gw + gx;
            let mut border = false;
            'outer: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = gx as i32 + dx;
                    let ny = gy as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < gw && (ny as usize) < gh {
                        if dark[ny as usize * gw + nx as usize] != dark[c] {
                            border = true;
                            break 'outer;
                        }
                    }
                }
            }

            let value = if border { UNKNOWN } else { area[c] };
            let x0 = gx * cell;
            let x1 = (x0 + cell).min(width);
            let y0 = gy * cell;
            let y1 = (y0 + cell).min(height);

            for y in y0..y1 {
                let row = y * width;
                for x in x0..x1 {
                    label[row + x] = value;
                }
            }

            if border {
                unknown += (x1 - x0) * (y1 - y0);
            }
        }
    }

    if unknown == 0 {
        return label;
    }

    // 4. Grow labels into the unknown border pixels.
    let mut queue: std::collections::VecDeque<usize> =
        std::collections::VecDeque::with_capacity(unknown + 16);
    grow_labels(&mut label, width, data, true, &mut queue);
    grow_labels(&mut label, width, data, false, &mut queue);

    for i in 0..label.len() {
        if label[i] == UNKNOWN {
            let gy = (i / width) / cell;
            let gx = (i % width) / cell;
            label[i] = area[gy * gw + gx];
        }
    }

    label
}

/// White-point dodge tables per dark region, keyed by label id.
pub fn area_dodges(width: usize, height: usize, data: &[u8], label: &[u8]) -> HashMap<u8, [[u8; 256]; 3]> {
    struct Hist {
        counts: Vec<u32>,
        sums: Vec<f64>,
        n: u32,
    }

    let mut hists: HashMap<u8, Hist> = HashMap::new();
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            let i = y * width + x;
            let k = label[i];
            if k != 0 {
                let entry = hists.entry(k).or_insert_with(|| Hist {
                    counts: vec![0u32; 4096],
                    sums: vec![0f64; 4096 * 3],
                    n: 0,
                });
                let p = i * 4;
                let r = data[p] as u32;
                let g = data[p + 1] as u32;
                let b = data[p + 2] as u32;
                let bin = (((r >> 4) << 8) | ((g >> 4) << 4) | (b >> 4)) as usize;
                entry.counts[bin] += 1;
                entry.n += 1;
                entry.sums[bin * 3] += r as f64;
                entry.sums[bin * 3 + 1] += g as f64;
                entry.sums[bin * 3 + 2] += b as f64;
            }
            x += 2;
        }
        y += 2;
    }

    let mut out = HashMap::new();
    for (k, hist) in hists {
        let mut best = 0usize;
        for b in 1..4096 {
            if hist.counts[b] > hist.counts[best] {
                best = b;
            }
        }
        let n = hist.counts[best];
        if n == 0 || hist.n == 0 {
            continue;
        }
        let bg = [
            hist.sums[best * 3] / n as f64,
            hist.sums[best * 3 + 1] / n as f64,
            hist.sums[best * 3 + 2] / n as f64,
        ];
        if n as f64 / hist.n as f64 >= 0.2 && luma_f(bg[0], bg[1], bg[2]) <= DARK_CELL {
            out.insert(k, dodge_tables(white_point_strength(bg)));
        }
    }
    out
}

/// Bradley adaptive threshold using a summed-area table.
pub fn adaptive_threshold(width: usize, height: usize, data: &mut [u8], window_size: usize, offset: f64) {
    let n = width * height;
    if n == 0 {
        return;
    }
    let pre = pre_threshold();
    let mut gray = vec![0u8; n];
    for i in 0..n {
        let p = i * 4;
        gray[i] = pre[luma(data[p] as u32, data[p + 1] as u32, data[p + 2] as u32) as usize];
    }

    let mut integral = vec![0u64; n];
    for y in 0..height {
        let mut row_sum: u64 = 0;
        let row = y * width;
        for x in 0..width {
            row_sum += gray[row + x] as u64;
            integral[row + x] = if y > 0 { integral[row - width + x] } else { 0 } + row_sum;
        }
    }

    let half = window_size >> 1;
    for y in 0..height {
        let y0 = y.saturating_sub(half);
        let y1 = (y + half).min(height - 1);
        for x in 0..width {
            let x0 = x.saturating_sub(half);
            let x1 = (x + half).min(width - 1);
            let area = ((x1 - x0 + 1) * (y1 - y0 + 1)) as f64;

            let mut sum = integral[y1 * width + x1];
            if x0 > 0 {
                sum -= integral[y1 * width + x0 - 1];
            }
            if y0 > 0 {
                sum -= integral[(y0 - 1) * width + x1];
            }
            if x0 > 0 && y0 > 0 {
                sum += integral[(y0 - 1) * width + x0 - 1];
            }

            let i = y * width + x;
            let value = if (gray[i] as f64) < sum as f64 / area - offset {
                0u8
            } else {
                255u8
            };
            let p = i * 4;
            data[p] = value;
            data[p + 1] = value;
            data[p + 2] = value;
        }
    }
}

/// Run every enabled filter over an RGBA buffer, in place.
pub fn apply_pixel_filters(data: &mut [u8], width: usize, height: usize, settings: &Settings) {
    let invert = settings.invert;
    let active =
        invert || settings.clear_background || settings.grayscale || settings.black_white;
    if !active || width == 0 || height == 0 || data.len() < width * height * 4 {
        return;
    }

    let invert_table = invert_lut();
    let gray = gray_curve();

    let mut labels: Option<Vec<u8>> = None;
    let mut dodges: HashMap<u8, [[u8; 256]; 3]> = HashMap::new();
    let mut page_dodge: Option<[[u8; 256]; 3]> = None;

    if invert && settings.preserve_images {
        let computed = smart_invert_labels(width, height, data);
        if settings.white_background {
            dodges = area_dodges(width, height, data, &computed);
        }
        labels = Some(computed);
    } else if invert && settings.white_background {
        if let Some(bg) = detect_background(width, height, data, None) {
            page_dodge = Some(dodge_tables(white_point_strength(bg)));
        }
    }

    let total = width * height;
    for i in 0..total {
        let p = i * 4;
        let mut r = data[p] as f64;
        let mut g = data[p + 1] as f64;
        let mut b = data[p + 2] as f64;

        if invert {
            let k = labels.as_ref().map(|l| l[i]).unwrap_or(1);
            if k != 0 {
                r = invert_table[r as usize] as f64;
                g = invert_table[g as usize] as f64;
                b = invert_table[b as usize] as f64;

                let dodge = match labels.as_ref() {
                    Some(_) => dodges.get(&k),
                    None => page_dodge.as_ref(),
                };
                if let Some(d) = dodge {
                    r = d[0][r as usize] as f64;
                    g = d[1][g as usize] as f64;
                    b = d[2][b as usize] as f64;
                }
            }
        }

        if settings.clear_background {
            let l = luma(r as u32, g as u32, b as u32) as f64;
            if l > 215.0 {
                r = 255.0;
                g = 255.0;
                b = 255.0;
            } else {
                let k = (l / 215.0).powf(1.35) * 215.0 / l.max(1.0);
                r = (r * k).min(255.0);
                g = (g * k).min(255.0);
                b = (b * k).min(255.0);
            }
        }

        if settings.grayscale && !settings.black_white {
            let value = gray[luma(r as u32, g as u32, b as u32) as usize];
            r = value as f64;
            g = value as f64;
            b = value as f64;
        }

        data[p] = r.clamp(0.0, 255.0) as u8;
        data[p + 1] = g.clamp(0.0, 255.0) as u8;
        data[p + 2] = b.clamp(0.0, 255.0) as u8;
    }

    if settings.black_white {
        adaptive_threshold(width, height, data, 34, 10.0);
    }
}

/// Build a solid dark-navy RGBA buffer, used by tests and the preview.
pub fn filled(width: usize, height: usize, rgb: [u8; 3]) -> Vec<u8> {
    let mut data = vec![0u8; width * height * 4];
    for chunk in data.chunks_exact_mut(4) {
        chunk[0] = rgb[0];
        chunk[1] = rgb[1];
        chunk[2] = rgb[2];
        chunk[3] = 255;
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luma_endpoints_and_dark_navy() {
        assert_eq!(luma(0, 0, 0), 0);
        assert_eq!(luma(255, 255, 255), 255);
        assert!(luma(20, 30, 45) < 110);
    }

    #[test]
    fn lut_shapes() {
        let inv = invert_lut();
        assert_eq!(inv[0], 255);
        assert_eq!(inv[255], 0);
        let curve = gray_curve();
        assert_eq!(curve[239], 255);
        let pre = pre_threshold();
        assert_eq!(pre[0], 0);
        assert_eq!(pre[255], 255);
    }
}
