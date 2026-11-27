//! Browser bindings: one call in, one result out.

use crate::settings::Settings;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

fn read_files(files: &js_sys::Array) -> Vec<Vec<u8>> {
    let mut out = Vec::with_capacity(files.length() as usize);
    for i in 0..files.length() {
        let value = files.get(i);
        if js_sys::Uint8Array::instanceof(&value) {
            out.push(js_sys::Uint8Array::new(&value).to_vec());
        } else if js_sys::ArrayBuffer::instanceof(&value) {
            let buffer = js_sys::ArrayBuffer::from(value);
            out.push(js_sys::Uint8Array::new(&buffer).to_vec());
        }
    }
    out
}

fn parse_settings(value: JsValue) -> Settings {
    if value.is_undefined() || value.is_null() {
        return Settings::default();
    }
    serde_wasm_bindgen::from_value(value).unwrap_or_default()
}

fn make_object(
    bytes: Vec<u8>,
    sheets: usize,
    pages: usize,
    pipeline: &str,
) -> Result<JsValue, JsValue> {
    let object = js_sys::Object::new();
    let array = js_sys::Uint8Array::from(bytes.as_slice());
    let set = |key: &str, value: JsValue| {
        js_sys::Reflect::set(&object, &JsValue::from_str(key), &value)
    };
    set("bytes", array.into())?;
    set("sheets", JsValue::from_f64(sheets as f64))?;
    set("pages", JsValue::from_f64(pages as f64))?;
    set("pipeline", JsValue::from_str(pipeline))?;
    set("size", JsValue::from_f64(bytes.len() as f64))?;
    Ok(object.into())
}

/// Run the whole pipeline. Returns `{ bytes, sheets, pages, pipeline, size }`.
#[wasm_bindgen]
pub fn process(
    files: js_sys::Array,
    pages: Vec<u32>,
    settings: JsValue,
) -> Result<JsValue, JsValue> {
    let inputs = read_files(&files);
    if inputs.is_empty() {
        return Err(JsValue::from_str("Add at least one PDF."));
    }
    let settings = parse_settings(settings);

    let result = crate::pipeline::process_pdf(&inputs, &pages, &settings)
        .map_err(|error| JsValue::from_str(&error))?;

    make_object(result.bytes, result.sheets, result.pages, result.pipeline)
}

/// Render one filtered page for the live preview.
/// Returns `{ width, height, rgba }`.
#[wasm_bindgen]
pub fn render_preview(
    files: js_sys::Array,
    page: u32,
    settings: JsValue,
    max_side: f32,
) -> Result<JsValue, JsValue> {
    let inputs = read_files(&files);
    if inputs.is_empty() {
        return Err(JsValue::from_str("Add at least one PDF."));
    }
    let settings = parse_settings(settings);

    let (width, height, rgba) =
        crate::pipeline::preview_page(&inputs, page, &settings, max_side)
            .map_err(|error| JsValue::from_str(&error))?;

    let object = js_sys::Object::new();
    let array = js_sys::Uint8Array::from(rgba.as_slice());
    js_sys::Reflect::set(&object, &JsValue::from_str("width"), &JsValue::from_f64(width as f64))?;
    js_sys::Reflect::set(&object, &JsValue::from_str("height"), &JsValue::from_f64(height as f64))?;
    js_sys::Reflect::set(&object, &JsValue::from_str("rgba"), &array)?;
    Ok(object.into())
}

/// Number of pages in a PDF.
#[wasm_bindgen]
pub fn page_count(bytes: &[u8]) -> Result<u32, JsValue> {
    crate::pipeline::count_pages(bytes)
        .map(|count| count as u32)
        .map_err(|error| JsValue::from_str(&error))
}

/// Size of one page in points, for the preview geometry.
#[wasm_bindgen]
pub fn page_size_of(bytes: &[u8], index: u32) -> Result<Vec<f64>, JsValue> {
    crate::pdf::page_size(bytes, index as usize)
        .map(|(w, h)| vec![w, h])
        .map_err(|error| JsValue::from_str(&error))
}

/// Concatenate PDFs in order, returning the merged document.
#[wasm_bindgen]
pub fn merge(files: js_sys::Array) -> Result<Vec<u8>, JsValue> {
    let inputs = read_files(&files);
    crate::pdf::merge_documents(&inputs).map_err(|error| JsValue::from_str(&error))
}

/// Engine version, shown in the footer.
#[wasm_bindgen]
pub fn version() -> String {
    crate::version().to_string()
}

// ---------------------------------------------------------------------------
// Primitives, exposed so the test harness can verify every algorithm through
// the same build the browser runs.
// ---------------------------------------------------------------------------

#[wasm_bindgen]
pub fn luma(r: u32, g: u32, b: u32) -> u32 {
    crate::filters::luma(r, g, b) as u32
}

#[wasm_bindgen]
pub fn dominant_color(data: &[u8], width: u32, height: u32) -> JsValue {
    let (w, h) = (width as usize, height as usize);
    match crate::filters::dominant_color(w, h, data, crate::filters::Rect::full(w, h)) {
        Some(result) => {
            let object = js_sys::Object::new();
            let color = js_sys::Float64Array::from(&result.color[..]);
            let _ = js_sys::Reflect::set(&object, &JsValue::from_str("color"), &color);
            let _ = js_sys::Reflect::set(
                &object,
                &JsValue::from_str("share"),
                &JsValue::from_f64(result.share),
            );
            object.into()
        }
        None => JsValue::NULL,
    }
}

#[wasm_bindgen]
pub fn detect_background(data: &[u8], width: u32, height: u32) -> JsValue {
    let (w, h) = (width as usize, height as usize);
    match crate::filters::detect_background(w, h, data, None) {
        Some(color) => js_sys::Float64Array::from(&color[..]).into(),
        None => JsValue::NULL,
    }
}

#[wasm_bindgen]
pub fn white_point_strength(bg: &[f64]) -> Vec<f64> {
    let input = [
        *bg.first().unwrap_or(&0.0),
        *bg.get(1).unwrap_or(&0.0),
        *bg.get(2).unwrap_or(&0.0),
    ];
    crate::filters::white_point_strength(input).to_vec()
}

#[wasm_bindgen]
pub fn smart_invert_labels(data: &[u8], width: u32, height: u32) -> Vec<u8> {
    crate::filters::smart_invert_labels(width as usize, height as usize, data)
}

#[wasm_bindgen]
pub fn adaptive_threshold(
    data: &[u8],
    width: u32,
    height: u32,
    window: u32,
    offset: f64,
) -> Vec<u8> {
    let mut buffer = data.to_vec();
    crate::filters::adaptive_threshold(
        width as usize,
        height as usize,
        &mut buffer,
        window as usize,
        offset,
    );
    buffer
}

#[wasm_bindgen]
pub fn apply_filters(data: &[u8], width: u32, height: u32, settings: JsValue) -> Vec<u8> {
    let mut buffer = data.to_vec();
    let settings = parse_settings(settings);
    crate::filters::apply_pixel_filters(&mut buffer, width as usize, height as usize, &settings);
    buffer
}

#[wasm_bindgen]
pub fn sheet_size(page_w: f64, page_h: f64, settings: JsValue) -> Vec<f64> {
    let settings = parse_settings(settings);
    let (w, h) = crate::layout::calculate_sheet_size(&settings, page_w, page_h);
    vec![w, h]
}

#[wasm_bindgen]
pub fn sheet_grid(
    sheet_w: f64,
    sheet_h: f64,
    rows: u32,
    cols: u32,
    margin: f64,
    gap: f64,
) -> JsValue {
    let grid = crate::layout::calculate_sheet_grid(
        sheet_w,
        sheet_h,
        rows as usize,
        cols as usize,
        margin,
        gap,
    );

    let cells = js_sys::Array::new();
    for cell in &grid.cells {
        let object = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("x"), &JsValue::from_f64(cell.x));
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("y"), &JsValue::from_f64(cell.y));
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("w"), &JsValue::from_f64(cell.w));
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("h"), &JsValue::from_f64(cell.h));
        cells.push(&object);
    }

    let lines = js_sys::Array::new();
    for line in &grid.lines {
        let object = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("x1"), &JsValue::from_f64(line.x1));
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("y1"), &JsValue::from_f64(line.y1));
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("x2"), &JsValue::from_f64(line.x2));
        let _ = js_sys::Reflect::set(&object, &JsValue::from_str("y2"), &JsValue::from_f64(line.y2));
        lines.push(&object);
    }

    let object = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&object, &JsValue::from_str("cells"), &cells);
    let _ = js_sys::Reflect::set(&object, &JsValue::from_str("lines"), &lines);
    object.into()
}

#[wasm_bindgen]
pub fn fit_in_cell(
    cell_x: f64,
    cell_y: f64,
    cell_w: f64,
    cell_h: f64,
    w: f64,
    h: f64,
) -> Vec<f64> {
    let cell = crate::layout::Cell { x: cell_x, y: cell_y, w: cell_w, h: cell_h };
    let placement = crate::layout::fit_in_cell(cell, w, h);
    vec![placement.x, placement.y, placement.w, placement.h, placement.scale]
}

#[wasm_bindgen]
pub fn booklet_sheets(pages: Vec<u32>) -> JsValue {
    let sheets = crate::booklet::generate_booklet_sheets(&pages);
    let out = js_sys::Array::new();
    for sheet in sheets {
        let object = js_sys::Object::new();
        for (name, pair) in [("front", sheet.front), ("back", sheet.back)] {
            let inner = js_sys::Object::new();
            let _ = js_sys::Reflect::set(
                &inner,
                &JsValue::from_str("leftPageNum"),
                &JsValue::from_f64(pair.left_page as f64),
            );
            let _ = js_sys::Reflect::set(
                &inner,
                &JsValue::from_str("rightPageNum"),
                &JsValue::from_f64(pair.right_page as f64),
            );
            let _ = js_sys::Reflect::set(&object, &JsValue::from_str(name), &inner);
        }
        out.push(&object);
    }
    out.into()
}
