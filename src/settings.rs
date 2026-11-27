//! Settings, paper sizes and defaults.

use serde::Deserialize;

/// PDF points per millimetre.
pub const MM_TO_PT: f64 = 72.0 / 25.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaperSize {
    A4,
    A5,
    A3,
    Letter,
    Legal,
    Original,
}

impl PaperSize {
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "a4" => Self::A4,
            "a5" => Self::A5,
            "a3" => Self::A3,
            "letter" => Self::Letter,
            "legal" => Self::Legal,
            "original" => Self::Original,
            _ => return None,
        })
    }

    /// Sheet size in points, or `None` for "use the source page size".
    pub fn dimensions(self) -> Option<(f64, f64)> {
        Some(match self {
            Self::A4 => (595.28, 841.89),
            Self::A5 => (419.53, 595.28),
            Self::A3 => (841.89, 1190.55),
            Self::Letter => (612.0, 792.0),
            Self::Legal => (612.0, 1008.0),
            Self::Original => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QualityPreset {
    Low,
    Medium,
    High,
}

impl QualityPreset {
    pub fn render_scale(self) -> f32 {
        match self {
            Self::Low => 1.25,
            Self::Medium => 2.0,
            Self::High => 3.0,
        }
    }

    pub fn jpeg_quality(self) -> f32 {
        match self {
            Self::Low => 0.8,
            Self::Medium => 0.88,
            Self::High => 0.94,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BookletPageNumbers {
    Each,
    Sheet,
    None,
}

/// Everything the engine needs to turn slides into sheets.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    // Colour and image filters
    pub invert: bool,
    pub white_background: bool,
    pub preserve_images: bool,
    pub clear_background: bool,
    pub grayscale: bool,
    pub black_white: bool,

    // Layout
    pub rows: usize,
    pub cols: usize,
    pub paper: PaperSize,
    pub orientation: Orientation,
    pub margin_mm: f64,
    pub gap_mm: f64,
    pub booklet: bool,
    pub booklet_page_numbers: BookletPageNumbers,
    pub booklet_center_line: bool,
    pub booklet_creep_mm: f64,

    // Enhancements
    pub quality: QualityPreset,
    pub separators: bool,
    pub page_numbers: bool,
    pub page_number_start: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            invert: true,
            white_background: true,
            preserve_images: true,
            clear_background: false,
            grayscale: false,
            black_white: false,

            rows: 3,
            cols: 1,
            paper: PaperSize::A4,
            orientation: Orientation::Portrait,
            margin_mm: 10.0,
            gap_mm: 4.0,
            booklet: false,
            booklet_page_numbers: BookletPageNumbers::Each,
            booklet_center_line: true,
            booklet_creep_mm: 0.0,

            quality: QualityPreset::Medium,
            separators: false,
            page_numbers: false,
            page_number_start: 1,
        }
    }
}

impl Settings {
    pub fn margin_pt(&self) -> f64 {
        self.margin_mm * MM_TO_PT
    }

    pub fn gap_pt(&self) -> f64 {
        self.gap_mm * MM_TO_PT
    }

    pub fn creep_pt(&self) -> f64 {
        self.booklet_creep_mm * MM_TO_PT
    }

    /// Any filter that needs pixels rather than PDF operators.
    pub fn uses_raster_pipeline(&self) -> bool {
        (self.invert && self.preserve_images)
            || self.clear_background
            || self.grayscale
            || self.black_white
    }

    pub fn cells_per_sheet(&self) -> usize {
        (self.rows.max(1)) * (self.cols.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_reference_app() {
        let s = Settings::default();
        assert!(s.invert && s.white_background && s.preserve_images);
        assert!(!s.clear_background && !s.grayscale && !s.black_white);
        assert_eq!((s.rows, s.cols), (3, 1));
        assert_eq!(s.paper, PaperSize::A4);
        assert_eq!(s.orientation, Orientation::Portrait);
        assert_eq!(s.margin_mm, 10.0);
        assert_eq!(s.gap_mm, 4.0);
    }

    #[test]
    fn paper_sizes_are_correct() {
        assert_eq!(PaperSize::A4.dimensions(), Some((595.28, 841.89)));
        assert_eq!(PaperSize::Letter.dimensions(), Some((612.0, 792.0)));
        assert_eq!(PaperSize::Original.dimensions(), None);
    }

    #[test]
    fn raster_pipeline_trigger_matches_reference() {
        let mut s = Settings::default();
        assert!(s.uses_raster_pipeline(), "preserve images forces raster");

        s.preserve_images = false;
        assert!(!s.uses_raster_pipeline(), "plain invert stays vector");

        s.grayscale = true;
        assert!(s.uses_raster_pipeline());
    }
}
