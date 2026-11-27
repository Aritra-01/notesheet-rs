//! The end-to-end pipeline: merge, render, filter, impose, compose.

use crate::booklet::{generate_booklet_sheets, physical_pages};
use crate::filters::apply_pixel_filters;
use crate::layout::{calculate_sheet_grid, calculate_sheet_size, fit_in_cell};
use crate::pdf::{compose, merge_documents, page_size, ImageRgb, SheetSpec};
use crate::raster::render_page;
use crate::settings::{Orientation, Settings};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ProcessResult {
    pub bytes: Vec<u8>,
    pub sheets: usize,
    pub pages: usize,
    pub pipeline: &'static str,
}

/// Turn dark slides into print-ready sheets.
pub fn process_pdf(
    inputs: &[Vec<u8>],
    page_numbers: &[u32],
    settings: &Settings,
) -> Result<ProcessResult, String> {
    if page_numbers.is_empty() {
        return Err("No pages selected to process.".to_string());
    }

    let merged = merge_documents(inputs)?;
    let raster = settings.uses_raster_pipeline();
    let pipeline = if raster { "raster" } else { "vector" };

    // Sheet geometry is taken from the first selected page.
    let first_index = (page_numbers[0].saturating_sub(1)) as usize;
    let (first_w, first_h) = page_size(&merged, first_index)?;

    // Booklet pages are always folded landscape, two halves side by side.
    let booklet_settings = Settings {
        orientation: Orientation::Landscape,
        ..settings.clone()
    };
    let geometry = if settings.booklet {
        calculate_sheet_size(&booklet_settings, first_w, first_h)
    } else {
        calculate_sheet_size(settings, first_w, first_h)
    };

    let grid = if settings.booklet {
        calculate_sheet_grid(geometry.0, geometry.1, 1, 2, settings.margin_pt(), 0.0)
    } else {
        calculate_sheet_grid(
            geometry.0,
            geometry.1,
            settings.rows,
            settings.cols,
            settings.margin_pt(),
            settings.gap_pt(),
        )
    };

    // Plan: a list of sheets, each a list of source page numbers (0 = blank).
    let mut plan: Vec<Vec<u32>> = Vec::new();
    let sheet_count;

    if settings.booklet {
        let imposed = generate_booklet_sheets(page_numbers);
        // Folded sheets, not physical sides.
        sheet_count = imposed.len();
        for pair in physical_pages(&imposed) {
            plan.push(vec![pair.left_page, pair.right_page]);
        }
    } else {
        let per_sheet = settings.cells_per_sheet().max(1);
        for chunk in page_numbers.chunks(per_sheet) {
            let mut slots: Vec<u32> = chunk.to_vec();
            slots.resize(per_sheet, 0);
            plan.push(slots);
        }
        sheet_count = plan.len();
    }

    if plan.is_empty() {
        return Err("Nothing to lay out.".to_string());
    }

    // Render each distinct page once.
    let mut cache: HashMap<u32, ImageRgb> = HashMap::new();
    let scale = settings.quality.render_scale();

    for slot in plan.iter().flatten() {
        let page = *slot;
        if page == 0 || cache.contains_key(&page) {
            continue;
        }
        let index = (page - 1) as usize;
        let mut rendered = render_page(&merged, index, scale)?;

        if raster {
            apply_pixel_filters(&mut rendered.rgba, rendered.width, rendered.height, settings);
        } else {
            // The vector path only needs a plain inversion of the sampled page.
            let mut plain = Settings {
                preserve_images: false,
                white_background: false,
                clear_background: false,
                grayscale: false,
                black_white: false,
                ..settings.clone()
            };
            plain.invert = settings.invert;
            if plain.invert {
                apply_pixel_filters(&mut rendered.rgba, rendered.width, rendered.height, &plain);
            }
        }

        cache.insert(
            page,
            ImageRgb::from_rgba(rendered.width, rendered.height, &rendered.rgba),
        );
    }

    // Build the sheets.
    let mut sheets: Vec<SheetSpec> = Vec::with_capacity(plan.len());
    for (sheet_index, slots) in plan.iter().enumerate() {
        let mut placements = Vec::new();

        for (slot_index, page) in slots.iter().enumerate() {
            if *page == 0 {
                continue;
            }
            let Some(cell) = grid.cells.get(slot_index).copied() else {
                continue;
            };
            if !cache.contains_key(page) {
                continue;
            }

            // Fit against the source page's *point* size so the aspect ratio is
            // correct regardless of the render scale.
            let (pw, ph) = page_size(&merged, (*page - 1) as usize).unwrap_or((first_w, first_h));
            placements.push((*page as usize, fit_in_cell(cell, pw, ph)));
        }

        sheets.push(SheetSpec {
            placements,
            lines: if settings.separators {
                grid.lines.clone()
            } else {
                Vec::new()
            },
            label: if settings.page_numbers {
                Some((settings.page_number_start + sheet_index as u32).to_string())
            } else {
                None
            },
            shift_x: if settings.booklet && settings.booklet_creep_mm > 0.0 {
                let centre = sheet_index as f64 - (plan.len() as f64 - 1.0) / 2.0;
                -centre * settings.creep_pt()
            } else {
                0.0
            },
        });
    }

    // Flatten the cache into a stable image list and remap indices.
    let mut images: Vec<ImageRgb> = Vec::with_capacity(cache.len());
    let mut index_of: HashMap<usize, usize> = HashMap::new();
    for page in plan.iter().flatten() {
        if *page == 0 {
            continue;
        }
        let key = *page as usize;
        if index_of.contains_key(&key) {
            continue;
        }
        if let Some(image) = cache.remove(page) {
            index_of.insert(key, images.len());
            images.push(image);
        }
    }

    for sheet in &mut sheets {
        sheet.placements = sheet
            .placements
            .iter()
            .filter_map(|(page, placement)| {
                index_of
                    .get(page)
                    .map(|&index| (index, *placement))
            })
            .collect();
    }

    let bytes = compose(geometry.0, geometry.1, &sheets, &images, settings)?;

    Ok(ProcessResult {
        bytes,
        sheets: sheet_count,
        pages: page_numbers.len(),
        pipeline,
    })
}

/// Render a single page for the live canvas preview.
pub fn preview_page(
    inputs: &[Vec<u8>],
    page: u32,
    settings: &Settings,
    max_side: f32,
) -> Result<(usize, usize, Vec<u8>), String> {
    let merged = merge_documents(inputs)?;
    let index = page.saturating_sub(1) as usize;
    let (pw, ph) = page_size(&merged, index)?;

    let longest = (pw.max(ph)).max(1.0);
    let scale = ((max_side as f64) / longest).clamp(0.1, 3.0) as f32;

    let mut rendered = render_page(&merged, index, scale)?;
    apply_pixel_filters(
        &mut rendered.rgba,
        rendered.width,
        rendered.height,
        settings,
    );

    Ok((rendered.width, rendered.height, rendered.rgba))
}

/// Page count of a single PDF, used to build the thumbnail grid.
pub fn count_pages(bytes: &[u8]) -> Result<usize, String> {
    crate::pdf::page_count(bytes)
}
