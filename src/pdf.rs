//! PDF reading, merging and sheet composition (lopdf).

use crate::layout::{Placement, SeparatorLine};
use crate::settings::Settings;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;
use std::io::Write;

pub type Res<T> = Result<T, String>;

fn oid(number: u32) -> ObjectId {
    (number, 0)
}

fn open(bytes: &[u8]) -> Res<Document> {
    if !bytes.windows(4).any(|w| w == b"%PDF") {
        return Err("That file is not a valid PDF.".to_string());
    }
    let mut doc = Document::load_mem(bytes).map_err(|e| format!("Could not read PDF: {e}"))?;
    doc.adjust_zero_pages();
    Ok(doc)
}

fn save(doc: &mut Document) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Could not write PDF: {e}"))?;
    Ok(out)
}

fn remap(object: &mut Object, map: &HashMap<ObjectId, ObjectId>) {
    match object {
        Object::Reference(id) => {
            if let Some(new) = map.get(id) {
                *id = *new;
            }
        }
        Object::Array(items) => items.iter_mut().for_each(|item| remap(item, map)),
        Object::Dictionary(dict) => dict.iter_mut().for_each(|(_, value)| remap(value, map)),
        Object::Stream(stream) => stream.dict.iter_mut().for_each(|(_, value)| remap(value, map)),
        _ => {}
    }
}

/// Concatenate PDFs, preserving page order.
pub fn merge_documents(inputs: &[Vec<u8>]) -> Res<Vec<u8>> {
    if inputs.is_empty() {
        return Err("Add at least one PDF.".to_string());
    }
    if inputs.len() == 1 {
        // Validate but otherwise pass through untouched.
        open(&inputs[0])?;
        return Ok(inputs[0].clone());
    }

    let mut merged = Document::with_version("1.7");
    let mut next_id = 1u32;
    let mut all_pages: Vec<ObjectId> = Vec::new();

    for bytes in inputs {
        let doc = open(bytes)?;
        let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();

        let mut old_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
        old_ids.sort_by_key(|id| (id.0, id.1));
        let mut map: HashMap<ObjectId, ObjectId> = HashMap::with_capacity(old_ids.len());
        for old in old_ids {
            map.insert(old, oid(next_id));
            next_id += 1;
        }

        for (old_id, object) in doc.objects.iter() {
            let Some(&new_id) = map.get(old_id) else { continue };
            let mut object = object.clone();
            remap(&mut object, &map);
            merged.objects.insert(new_id, object);
        }

        for page in pages {
            if let Some(&new_page) = map.get(&page) {
                all_pages.push(new_page);
            }
        }
    }

    if all_pages.is_empty() {
        return Err("Those PDFs have no pages.".to_string());
    }

    let pages_id = oid(next_id);
    next_id += 1;

    for &page in &all_pages {
        if let Ok(dict) = merged.get_dictionary_mut(page) {
            dict.set("Type", "Page");
            dict.set("Parent", pages_id);
        }
    }

    let mut tree = Dictionary::new();
    tree.set("Type", "Pages");
    tree.set(
        "Kids",
        Object::Array(all_pages.iter().map(|&id| Object::Reference(id)).collect()),
    );
    tree.set("Count", all_pages.len() as i64);
    merged.objects.insert(pages_id, Object::Dictionary(tree));

    let catalog = oid(next_id);
    let mut dict = Dictionary::new();
    dict.set("Type", "Catalog");
    dict.set("Pages", pages_id);
    merged.objects.insert(catalog, Object::Dictionary(dict));

    merged.trailer.set("Root", catalog);
    merged.max_id = next_id;
    merged.renumber_objects();

    save(&mut merged)
}

/// One rendered page as 8-bit RGB.
pub struct ImageRgb {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl ImageRgb {
    /// Drop the alpha channel and flatten onto white.
    pub fn from_rgba(width: usize, height: usize, rgba: &[u8]) -> Self {
        let mut data = Vec::with_capacity(width * height * 3);
        for pixel in rgba.chunks_exact(4) {
            let a = pixel[3] as u32;
            for channel in 0..3 {
                let value = pixel[channel] as u32;
                // Composite over white.
                let out = (value * a + 255 * (255 - a)) / 255;
                data.push(out as u8);
            }
        }
        Self { width, height, data }
    }
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    let _ = encoder.write_all(data);
    encoder.finish().unwrap_or_default()
}

/// What to draw on one output sheet.
pub struct SheetSpec {
    /// `(image index, placement)` pairs.
    pub placements: Vec<(usize, Placement)>,
    pub lines: Vec<SeparatorLine>,
    pub label: Option<String>,
    /// Horizontal shift applied to every placement (booklet creep).
    pub shift_x: f64,
}

/// Build the output PDF: one page per sheet, each carrying its rendered slides.
pub fn compose(
    sheet_w: f64,
    sheet_h: f64,
    sheets: &[SheetSpec],
    images: &[ImageRgb],
    settings: &Settings,
) -> Res<Vec<u8>> {
    if sheets.is_empty() {
        return Err("Nothing to write.".to_string());
    }

    let mut doc = Document::with_version("1.7");
    let pages_id = oid(1);
    let mut next_id = 2u32;

    // One XObject per image, shared across sheets.
    let mut image_ids: Vec<ObjectId> = Vec::with_capacity(images.len());
    for image in images {
        let mut dict = Dictionary::new();
        dict.set("Type", "XObject");
        dict.set("Subtype", "Image");
        dict.set("Width", image.width as i64);
        dict.set("Height", image.height as i64);
        dict.set("ColorSpace", "DeviceRGB");
        dict.set("BitsPerComponent", 8);
        dict.set("Filter", "FlateDecode");

        let stream = Stream::new(dict, deflate(&image.data));
        let id = oid(next_id);
        next_id += 1;
        doc.objects.insert(id, Object::Stream(stream));
        image_ids.push(id);
    }

    let font_id = oid(next_id);
    next_id += 1;
    {
        let mut font = Dictionary::new();
        font.set("Type", "Font");
        font.set("Subtype", "Type1");
        font.set("BaseFont", "Helvetica");
        font.set("Encoding", "WinAnsiEncoding");
        doc.objects.insert(font_id, Object::Dictionary(font));
    }

    let mut kids: Vec<ObjectId> = Vec::with_capacity(sheets.len());

    for (index, sheet) in sheets.iter().enumerate() {
        let mut content = String::new();

        // White sheet background.
        content.push_str(&format!(
            "q 1 1 1 rg 0 0 {sheet_w:.3} {sheet_h:.3} re f Q\n"
        ));

        for (image_index, placement) in &sheet.placements {
            let Some(&image_id) = image_ids.get(*image_index) else {
                continue;
            };
            let x = placement.x + sheet.shift_x;
            // PDF images are stored top-down, so flip vertically about the cell.
            content.push_str(&format!(
                "q {w:.3} 0 0 -{h:.3} {x:.3} {y:.3} cm /Im{id} Do Q\n",
                w = placement.w,
                h = placement.h,
                x = x,
                y = placement.y + placement.h,
                id = image_id.0
            ));
        }

        if settings.separators {
            content.push_str("q 0.6 G 0.4 w 3 3 d\n");
            for line in &sheet.lines {
                content.push_str(&format!(
                    "{:.3} {:.3} m {:.3} {:.3} l S\n",
                    line.x1, line.y1, line.x2, line.y2
                ));
            }
            content.push_str("Q\n");
        }

        if settings.page_numbers {
            let label = sheet
                .label
                .clone()
                .unwrap_or_else(|| (settings.page_number_start + index as u32).to_string());
            content.push_str(&format!(
                "q 0 0 0 rg BT /F1 9 Tf 1 0 0 1 {x:.3} 12 Tm ({text}) Tj ET Q\n",
                x = sheet_w - 34.0,
                text = label
            ));
        }

        let content_id = oid(next_id);
        next_id += 1;
        doc.objects.insert(
            content_id,
            Object::Stream(Stream::new(Dictionary::new(), content.into_bytes())),
        );

        let mut resources = Dictionary::new();
        let mut xobjects = Dictionary::new();
        for (image_index, _) in &sheet.placements {
            if let Some(&image_id) = image_ids.get(*image_index) {
                xobjects.set(format!("Im{}", image_id.0), Object::Reference(image_id));
            }
        }
        resources.set("XObject", Object::Dictionary(xobjects));
        let mut fonts = Dictionary::new();
        fonts.set("F1", Object::Reference(font_id));
        resources.set("Font", Object::Dictionary(fonts));

        let page_id = oid(next_id);
        next_id += 1;
        let mut page = Dictionary::new();
        page.set("Type", "Page");
        page.set("Parent", pages_id);
        page.set(
            "MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(sheet_w as f32),
                Object::Real(sheet_h as f32),
            ]),
        );
        page.set("Resources", Object::Dictionary(resources));
        page.set("Contents", content_id);
        doc.objects.insert(page_id, Object::Dictionary(page));
        kids.push(page_id);
    }

    let mut tree = Dictionary::new();
    tree.set("Type", "Pages");
    tree.set(
        "Kids",
        Object::Array(kids.iter().map(|&id| Object::Reference(id)).collect()),
    );
    tree.set("Count", kids.len() as i64);
    doc.objects.insert(pages_id, Object::Dictionary(tree));

    let catalog = oid(next_id);
    let mut dict = Dictionary::new();
    dict.set("Type", "Catalog");
    dict.set("Pages", pages_id);
    doc.objects.insert(catalog, Object::Dictionary(dict));

    doc.trailer.set("Root", catalog);
    doc.max_id = next_id + 1;

    save(&mut doc)
}

/// Total page count of a PDF.
pub fn page_count(bytes: &[u8]) -> Res<usize> {
    Ok(open(bytes)?.get_pages().len())
}

/// Size of one page in points.
pub fn page_size(bytes: &[u8], index: usize) -> Res<(f64, f64)> {
    let doc = open(bytes)?;
    let id = doc
        .get_pages()
        .get(&((index + 1) as u32))
        .copied()
        .ok_or_else(|| format!("Page {} does not exist in this PDF.", index + 1))?;
    let dict = doc
        .get_dictionary(id)
        .map_err(|e| format!("Page dictionary error: {e}"))?;
    let media = dict
        .get(b"MediaBox")
        .ok()
        .and_then(|object| object.as_array().ok());

    if let Some(array) = media {
        let nums: Vec<f64> = array
            .iter()
            .filter_map(|object| match object {
                Object::Integer(i) => Some(*i as f64),
                Object::Real(r) => Some(*r as f64),
                _ => None,
            })
            .collect();
        if nums.len() == 4 {
            return Ok(((nums[2] - nums[0]).abs(), (nums[3] - nums[1]).abs()));
        }
    }
    Ok((612.0, 792.0))
}
