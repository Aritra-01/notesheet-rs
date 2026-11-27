//! Sheet geometry: paper selection, N-up grid, and fitting content into a cell.

use crate::settings::{Orientation, PaperSize, Settings};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeparatorLine {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetGrid {
    pub cells: Vec<Cell>,
    pub lines: Vec<SeparatorLine>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub scale: f64,
}

/// Sheet dimensions in points, rotated to the requested orientation.
pub fn calculate_sheet_size(settings: &Settings, first_page_w: f64, first_page_h: f64) -> (f64, f64) {
    let (mut w, mut h) = match settings.paper.dimensions() {
        Some(size) => size,
        None => (first_page_w, first_page_h),
    };

    let want_landscape = settings.orientation == Orientation::Landscape;
    if (w > h) != want_landscape {
        std::mem::swap(&mut w, &mut h);
    }

    (w, h)
}

/// Cell rectangles (PDF coordinates, origin bottom-left) plus separator lines.
pub fn calculate_sheet_grid(
    sheet_w: f64,
    sheet_h: f64,
    rows: usize,
    cols: usize,
    margin_pt: f64,
    gap_pt: f64,
) -> SheetGrid {
    let rows = rows.max(1);
    let cols = cols.max(1);

    let gap_x = if cols > 1 {
        gap_pt.min(((sheet_w - margin_pt * 2.0) * 0.5) / (cols - 1) as f64)
    } else {
        0.0
    };
    let gap_y = if rows > 1 {
        gap_pt.min(((sheet_h - margin_pt * 2.0) * 0.5) / (rows - 1) as f64)
    } else {
        0.0
    };

    let total_gaps_x = gap_x * (cols as f64 - 1.0);
    let total_gaps_y = gap_y * (rows as f64 - 1.0);

    let cell_w = (sheet_w - margin_pt * 2.0 - total_gaps_x) / cols as f64;
    let cell_h = (sheet_h - margin_pt * 2.0 - total_gaps_y) / rows as f64;

    let mut cells = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            cells.push(Cell {
                x: margin_pt + c as f64 * (cell_w + gap_x),
                y: sheet_h - margin_pt - (r as f64 + 1.0) * cell_h - r as f64 * gap_y,
                w: cell_w,
                h: cell_h,
            });
        }
    }

    let mut lines = Vec::new();
    for c in 1..cols {
        let x = margin_pt + c as f64 * cell_w + (c as f64 - 0.5) * gap_x;
        lines.push(SeparatorLine {
            x1: x,
            y1: margin_pt,
            x2: x,
            y2: sheet_h - margin_pt,
        });
    }
    for r in 1..rows {
        let y = sheet_h - margin_pt - r as f64 * cell_h - (r as f64 - 0.5) * gap_y;
        lines.push(SeparatorLine {
            x1: margin_pt,
            y1: y,
            x2: sheet_w - margin_pt,
            y2: y,
        });
    }

    SheetGrid { cells, lines }
}

/// Scale `w × h` to fit `cell` while preserving aspect ratio, then centre it.
pub fn fit_in_cell(cell: Cell, w: f64, h: f64) -> Placement {
    if w <= 0.0 || h <= 0.0 {
        return Placement { x: cell.x, y: cell.y, w: 0.0, h: 0.0, scale: 0.0 };
    }
    let scale = (cell.w / w).min(cell.h / h);
    let dw = w * scale;
    let dh = h * scale;
    Placement {
        x: cell.x + (cell.w - dw) / 2.0,
        y: cell.y + (cell.h - dh) / 2.0,
        w: dw,
        h: dh,
        scale,
    }
}

pub fn margin_mm_to_pt(margin_mm: f64) -> f64 {
    margin_mm * crate::settings::MM_TO_PT
}

pub fn gap_mm_to_pt(gap_mm: f64) -> f64 {
    gap_mm * crate::settings::MM_TO_PT
}

/// A sensible default page aspect for previews when no PDF is loaded.
pub fn default_page_size(paper: PaperSize) -> (f64, f64) {
    paper.dimensions().unwrap_or((842.0, 595.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(rows: usize, cols: usize, paper: PaperSize, orientation: Orientation) -> Settings {
        Settings { rows, cols, paper, orientation, ..Settings::default() }
    }

    #[test]
    fn a4_portrait_is_taller_than_wide() {
        let s = settings(3, 1, PaperSize::A4, Orientation::Portrait);
        let (w, h) = calculate_sheet_size(&s, 800.0, 450.0);
        assert!(w < h);
        assert!((w - 595.28).abs() < 0.01);
        assert!((h - 841.89).abs() < 0.01);
    }

    #[test]
    fn landscape_swaps_axes() {
        let s = settings(1, 1, PaperSize::A4, Orientation::Landscape);
        let (w, h) = calculate_sheet_size(&s, 800.0, 450.0);
        assert!(w > h);
    }

    #[test]
    fn original_paper_uses_source_page() {
        let s = settings(1, 1, PaperSize::Original, Orientation::Landscape);
        let (w, h) = calculate_sheet_size(&s, 800.0, 450.0);
        assert_eq!((w, h), (800.0, 450.0));
    }

    #[test]
    fn three_up_a4_grid() {
        let grid = calculate_sheet_grid(595.28, 841.89, 3, 1, 28.0, 12.0);
        assert_eq!(grid.cells.len(), 3);
        assert_eq!(grid.lines.len(), 2, "two horizontal separators");
        // Cells stack from the top of the sheet downwards.
        assert!(grid.cells[0].y > grid.cells[2].y);
        assert!((grid.cells[0].x - 28.0).abs() < 1e-9);
    }

    #[test]
    fn four_up_has_both_separator_kinds() {
        let grid = calculate_sheet_grid(841.89, 595.28, 2, 2, 20.0, 10.0);
        assert_eq!(grid.cells.len(), 4);
        // One vertical gap plus one horizontal gap.
        assert_eq!(grid.lines.len(), 2);
    }

    #[test]
    fn fit_preserves_aspect_ratio() {
        let cell = Cell { x: 10.0, y: 20.0, w: 200.0, h: 100.0 };
        let p = fit_in_cell(cell, 800.0, 450.0);
        assert!(p.w <= cell.w + 1e-9);
        assert!(p.h <= cell.h + 1e-9);
        assert!((p.w / p.h - 800.0 / 450.0).abs() < 1e-9);
        assert!((p.x + p.w / 2.0 - (cell.x + cell.w / 2.0)).abs() < 1e-9);
        assert!((p.y + p.h / 2.0 - (cell.y + cell.h / 2.0)).abs() < 1e-9);
    }
}
